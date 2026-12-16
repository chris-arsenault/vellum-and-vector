//! Unit tests for off-lattice `Realms` on small constructed inputs.
use super::*;
use crate::{
    civilization::{
        ancestries::Ancestry,
        chronicle::{
            ActivatedPlace, CandidateLocus, Era, HistoricRealm, LocusKind, PlaceRole, PlaceStatus,
            PolityRelation, WorldChronicle,
        },
        livelihood::{Economy, Exchange, Good, Livelihood, Trade},
        peoples::{
            Building, Cultures, Folk, FolkRank, Governance, Kinship, LandExtent, Pattern, Rite,
            Ways,
        },
        provisioning::{LandUse, Tract, TractMeta, WorkingLand},
        settlements::{Community, Order, Settlement, SettlementRole, Settlements},
    },
    continents::Continents,
    crafts::{CraftProduct, Magic, Tear},
    ecology::{
        Atmosphere, Character, Conditions, NaturalRegion, NaturalRegions, Relief, Warmth, Wetness,
    },
    hydrology::WaterNetwork,
    languages::Voice,
};
use atlas_map::regions::rectangle;
use atlas_spatial::geometry::NativeGeos;

fn make_ways(gov: Governance, pattern: Pattern, seafaring: f64) -> Ways {
    Ways {
        livings: [0.5, 0.3, 0.1, 0.08, 0.02],
        pattern,
        urbanism: 0.25,
        governance: gov,
        kinship: Kinship::Household,
        building: Building::Stone,
        rite: Rite::Burial,
        crafts: vec![],
        terraces: false,
        irrigation: false,
        seafaring,
    }
}

fn rect_region(
    name: &str,
    b: Bounds,
    wetness: Wetness,
    annual_mm: f64,
    coast_km: f64,
) -> NaturalRegion {
    NaturalRegion {
        id: Id::from_name(name),
        within: None,
        geometry: rectangle(b),
        area_km2: (b.2 - b.0) * (b.3 - b.1) / 1e6,
        character: Character {
            relief: Relief::Plain,
            landform: None,
            crust: None,
            warmth: Warmth::Temperate,
            wetness,
        },
        share: 1.0,
        conditions: Conditions {
            air: Atmosphere {
                mean_c: 13.,
                seasonal_range_c: 14.,
                annual_mm,
                ..Default::default()
            },
            height_m: 120.,
            slope: 0.02,
            valley: [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)],
            coast_km,
            floodplain: if wetness == Wetness::Humid { 0.2 } else { 0. },
            ..Default::default()
        },
    }
}

fn make_folk(name: &str, origin: Point, gov: Governance, pattern: Pattern, seafaring: f64) -> Folk {
    Folk {
        id: Id::from_name(name),
        parent: None,
        rank: FolkRank::People,
        family: Id::from_name("lang"),
        ancestry: Ancestry::Human,
        origin,
        voice: Voice::simple(crate::languages::BaseVoice::Marches, 1),
        ways: make_ways(gov, pattern, seafaring),
        focus: None,
        name: None,
        branch: None,
        folk_kind: None,
        openness: 0.55,
        blended_from: vec![],
        cause: None,
        cause_id: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn make_settlement(
    name: &str,
    center: Point,
    order: Order,
    census: u64,
    people: Id,
    faith: Option<Id>,
    role: SettlementRole,
    status: PlaceStatus,
) -> Settlement {
    let id = Id::from_name(name);
    let env = rectangle(Bounds(
        center[0] - 4_000.,
        center[1] - 4_000.,
        center[0] + 4_000.,
        center[1] + 4_000.,
    ));
    Settlement {
        id,
        name: Some(name.into()),
        center,
        envelope: env,
        role,
        functions: vec![role],
        order,
        reach_m: 35_000.,
        development: 0.5,
        census: Some(census),
        hinterland: census / 2,
        satellite_of: None,
        evidence: vec![],
        community: Community {
            peoples: vec![(people, 1.0)],
            faiths: faith.into_iter().map(|f| (f, 1.0)).collect(),
            tongues: vec![],
        },
        founding: "test".into(),
        status,
        site_qualities: vec![],
        chronicle: vec![],
        causes: vec![],
        substrate_language: None,
    }
}

fn empty_magic<'a>(veil: &'a CraftProduct) -> Magic<'a> {
    Magic::from_products(vec![(crate::processes::ProcessId::MagicVeil, veil)])
}

#[allow(clippy::too_many_arguments)]
fn run_realms(
    k: &dyn SpatialKernel,
    frame: Bounds,
    natural: &NaturalRegions,
    cultures: &Cultures,
    settlements: &Settlements,
    working_land: &WorkingLand,
    economy: &Economy,
    veil: &CraftProduct,
    chronicle: Option<&WorldChronicle>,
    controls: &RealmControls,
    parent: Option<&Realms>,
) -> Realms {
    let outline = rectangle(frame);
    let continents = Continents {
        land: vec![],
        ..Default::default()
    };
    let water = WaterNetwork::default();
    let magic = empty_magic(veil);
    let inputs = RealmsInputs {
        kernel: k,
        frame,
        wrap: None,
        outline: &outline,
        detail: if parent.is_some() {
            Detail::Region
        } else {
            Detail::World
        },
        terrain: None,
        continents: &continents,
        natural,
        biomes: None,
        cover: None,
        wildlife: None,
        water: &water,
        magic: &magic,
        cultures,
        chronicle,
        settlements,
        working_land,
        economy,
    };
    Realms::generate(&inputs, 7, controls, parent).unwrap()
}

/// A khanate seated between cultivated fields (west) and herding range (east) holds far
/// more of the range than of the fields; a kingdom from the same seat holds both alike.
#[test]
fn khanate_holds_range_over_cultivated_fields_while_kingdom_holds_both() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 1_000_000., 400_000.);
    let west = Bounds(0., 0., 500_000., 400_000.);
    let east = Bounds(500_000., 0., 1_000_000., 400_000.);
    let natural = NaturalRegions {
        regions: vec![
            rect_region("fields", west, Wetness::Humid, 950., 0.),
            rect_region("steppe", east, Wetness::SemiArid, 260., 0.),
        ],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let working = WorkingLand {
        tracts: vec![
            Tract {
                id: Id::from_name("t-west"),
                settlement: Id::from_name("seat"),
                use_kind: LandUse::Arable,
                geometry: rectangle(west),
                intensity: 0.9,
                access: [250_000., 200_000.],
                crops: vec![],
            },
            Tract {
                id: Id::from_name("t-east"),
                settlement: Id::from_name("seat"),
                use_kind: LandUse::Range,
                geometry: rectangle(east),
                intensity: 0.7,
                access: [750_000., 200_000.],
                crops: vec![],
            },
        ],
        tract_meta: vec![
            TractMeta {
                bounds: west,
                area_km2: 200_000.,
                rural_folk: 20_000.,
            },
            TractMeta {
                bounds: east,
                area_km2: 200_000.,
                rural_folk: 8_000.,
            },
        ],
        ..Default::default()
    };
    let west_rect = rectangle(west);
    let east_rect = rectangle(east);
    let veil = CraftProduct::default();

    let side_areas = |gov: Governance, pattern: Pattern| -> (f64, f64) {
        let folk = make_folk("folk", [500_000., 200_000.], gov, pattern, 0.);
        let cultures = Cultures {
            folk: vec![folk.clone()],
            lands: vec![LandExtent {
                culture: folk.id,
                geometry: rectangle(frame),
                area_km2: 400_000.,
            }],
            ..Default::default()
        };
        let settlements = Settlements {
            centers: vec![make_settlement(
                "seat",
                [500_000., 200_000.],
                Order::City,
                90_000,
                folk.id,
                None,
                SettlementRole::Market,
                PlaceStatus::Living,
            )],
            ..Default::default()
        };
        let realms = run_realms(
            &k,
            frame,
            &natural,
            &cultures,
            &settlements,
            &working,
            &Economy::default(),
            &veil,
            None,
            &RealmControls::default(),
            None,
        );
        let p = &realms.polities[0];
        let w_km2 = k
            .overlay(&p.territory, &west_rect, Overlay::Intersection)
            .unwrap()
            .and_then(|g| k.area(&g).ok())
            .unwrap_or(0.)
            / 1e6;
        let e_km2 = k
            .overlay(&p.territory, &east_rect, Overlay::Intersection)
            .unwrap()
            .and_then(|g| k.area(&g).ok())
            .unwrap_or(0.)
            / 1e6;
        (w_km2, e_km2)
    };

    let (k_west, k_east) = side_areas(Governance::Khanate, Pattern::Mobile);
    assert!(
        k_east > 2.0 * k_west,
        "khanate should hold >2x more steppe than fields: west={k_west:.0} km2 east={k_east:.0} km2"
    );

    let (king_west, king_east) = side_areas(Governance::Kingship, Pattern::Nucleated);
    assert!(
        king_west > 0.45 * king_east && king_east > 0.45 * king_west,
        "kingdom should hold fields and range comparably: west={king_west:.0} km2 east={king_east:.0} km2"
    );
}

/// A Confederacy gathers peer council towns of its people and launches territorial fronts
/// jointly across all peer seats under one polity.
#[test]
fn confederacy_shares_territory_across_multiple_peer_seats() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 1_200_000., 600_000.);
    let natural = NaturalRegions {
        regions: vec![rect_region("plain", frame, Wetness::Humid, 800., 0.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let folk = make_folk(
        "council-folk",
        [300_000., 300_000.],
        Governance::Council,
        Pattern::Nucleated,
        0.,
    );
    let cultures = Cultures {
        folk: vec![folk.clone()],
        lands: vec![LandExtent {
            culture: folk.id,
            geometry: rectangle(frame),
            area_km2: 720_000.,
        }],
        ..Default::default()
    };
    let t1 = make_settlement(
        "c-west",
        [250_000., 300_000.],
        Order::City,
        65_000,
        folk.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Living,
    );
    let t2 = make_settlement(
        "c-mid",
        [520_000., 300_000.],
        Order::Town,
        40_000,
        folk.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Living,
    );
    let t3 = make_settlement(
        "c-east",
        [760_000., 300_000.],
        Order::Town,
        35_000,
        folk.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Living,
    );
    let settlements = Settlements {
        centers: vec![t1.clone(), t2.clone(), t3.clone()],
        ..Default::default()
    };
    let controls = RealmControls {
        fragmentation: 0.25,
        ..Default::default()
    };
    let realms = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &settlements,
        &WorkingLand::default(),
        &Economy::default(),
        &CraftProduct::default(),
        None,
        &controls,
        None,
    );
    assert_eq!(
        realms.polities.len(),
        1,
        "peer council towns share one polity"
    );
    let conf = &realms.polities[0];
    assert_eq!(conf.form, Form::Confederacy);
    assert!(
        conf.seats.contains(&t2.id) && conf.seats.contains(&t3.id),
        "peer towns should be recorded as council seats: {:?}",
        conf.seats
    );
    assert_eq!(realms.holder(t1.center).map(|p| p.id), Some(conf.id));
    assert_eq!(realms.holder(t2.center).map(|p| p.id), Some(conf.id));
    assert_eq!(realms.holder(t3.center).map(|p| p.id), Some(conf.id));
}

/// WorldChronicle living realms, rivals, contested keeps, fallen predecessors, and ruined
/// places carry faithfully into Realms (and ruined settlements are never held).
#[test]
fn world_chronicle_realms_rivals_keeps_predecessors_and_ruins_respected() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 1_200_000., 600_000.);
    let r0 = Bounds(0., 0., 400_000., 600_000.);
    let r1 = Bounds(400_000., 0., 800_000., 600_000.);
    let r2 = Bounds(800_000., 0., 1_200_000., 600_000.);
    let natural = NaturalRegions {
        regions: vec![
            rect_region("west", r0, Wetness::Humid, 800., 0.),
            rect_region("mid", r1, Wetness::Humid, 800., 0.),
            rect_region("east", r2, Wetness::Humid, 800., 0.),
        ],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let f1 = make_folk(
        "westfolk",
        [200_000., 300_000.],
        Governance::Kingship,
        Pattern::Nucleated,
        0.,
    );
    let f2 = make_folk(
        "eastfolk",
        [980_000., 300_000.],
        Governance::Kingship,
        Pattern::Nucleated,
        0.,
    );
    let cultures = Cultures {
        folk: vec![f1.clone(), f2.clone()],
        lands: vec![
            LandExtent {
                culture: f1.id,
                geometry: rectangle(r0),
                area_km2: 240_000.,
            },
            LandExtent {
                culture: f2.id,
                geometry: rectangle(r2),
                area_km2: 240_000.,
            },
        ],
        ..Default::default()
    };
    let cap_a = make_settlement(
        "cap-a",
        [200_000., 300_000.],
        Order::City,
        80_000,
        f1.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Living,
    );
    let cap_b = make_settlement(
        "cap-b",
        [980_000., 300_000.],
        Order::City,
        80_000,
        f2.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Living,
    );
    let keep = make_settlement(
        "border-keep",
        [360_000., 300_000.],
        Order::Town,
        6_000,
        f1.id,
        None,
        SettlementRole::Stronghold,
        PlaceStatus::Contested,
    );
    let ruin = make_settlement(
        "dead-city",
        [240_000., 220_000.],
        Order::City,
        0,
        f1.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Ruined,
    );

    let realm_a = Id::from_name("realm-a");
    let realm_b = Id::from_name("realm-b");
    let fallen = Id::from_name("fallen-empire");
    let loc_a = Id::from_name("loc-a");
    let loc_b = Id::from_name("loc-b");
    let loc_keep = Id::from_name("loc-keep");

    let place = |s: &Settlement,
                 lid: Id,
                 role: PlaceRole,
                 status: PlaceStatus,
                 realm: Option<Id>,
                 rivals: Vec<Id>| ActivatedPlace {
        id: s.id,
        locus_id: lid,
        at: s.center,
        primary_role: role,
        roles: vec![role],
        status,
        founded_era: Era::LivingRealms,
        primary_people: Some(f1.id),
        peoples: vec![f1.id],
        presence: vec![],
        substrate_language: None,
        realm,
        rivals,
        pinned: false,
        name: None,
        requested_census: None,
        requested_envelope: None,
        site_qualities: vec![],
        causes: vec![],
        events: vec![],
        centrality: 1,
    };
    let chron = WorldChronicle {
        loci: vec![
            CandidateLocus {
                id: loc_a,
                at: cap_a.center,
                primary: LocusKind::RegionHeart,
                tags: vec![LocusKind::RegionHeart],
                region: Some(0),
                landmass: Some(0),
                island: false,
                partner: None,
                reach: None,
                commodity: None,
                crafts: vec![],
                quality: 0.8,
                causes: vec![],
                authored: None,
            },
            CandidateLocus {
                id: loc_b,
                at: cap_b.center,
                primary: LocusKind::RegionHeart,
                tags: vec![LocusKind::RegionHeart],
                region: Some(2),
                landmass: Some(0),
                island: false,
                partner: None,
                reach: None,
                commodity: None,
                crafts: vec![],
                quality: 0.8,
                causes: vec![],
                authored: None,
            },
        ],
        places: vec![
            place(
                &cap_a,
                loc_a,
                PlaceRole::HomelandSeat,
                PlaceStatus::Living,
                Some(realm_a),
                vec![],
            ),
            place(
                &cap_b,
                loc_b,
                PlaceRole::HomelandSeat,
                PlaceStatus::Living,
                Some(realm_b),
                vec![],
            ),
            place(
                &keep,
                loc_keep,
                PlaceRole::ContestedKeep,
                PlaceStatus::Contested,
                Some(realm_a),
                vec![realm_a, realm_b],
            ),
        ],
        realms: vec![
            HistoricRealm {
                id: fallen,
                capital_locus: loc_a,
                founder_people: f1.id,
                governance: Governance::Kingship,
                living: false,
                claimed_regions: vec![1],
                rivals: vec![],
                seats: vec![],
                relations: vec![],
            },
            HistoricRealm {
                id: realm_a,
                capital_locus: loc_a,
                founder_people: f1.id,
                governance: Governance::Kingship,
                living: true,
                claimed_regions: vec![0],
                rivals: vec![realm_b],
                seats: vec![cap_a.id, keep.id],
                relations: vec![
                    (realm_b, PolityRelation::Rival),
                    (fallen, PolityRelation::SuccessorOf),
                ],
            },
            HistoricRealm {
                id: realm_b,
                capital_locus: loc_b,
                founder_people: f2.id,
                governance: Governance::Kingship,
                living: true,
                claimed_regions: vec![2],
                rivals: vec![realm_a],
                seats: vec![cap_b.id],
                relations: vec![(realm_a, PolityRelation::Rival)],
            },
        ],
        ..Default::default()
    };

    let settlements = Settlements {
        centers: vec![cap_a.clone(), cap_b.clone(), keep.clone(), ruin.clone()],
        ..Default::default()
    };
    let realms = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &settlements,
        &WorkingLand::default(),
        &Economy::default(),
        &CraftProduct::default(),
        Some(&chron),
        &RealmControls::default(),
        None,
    );

    let pa = realms
        .polities
        .iter()
        .find(|p| p.id == realm_a)
        .expect("realm_a present");
    let pb = realms
        .polities
        .iter()
        .find(|p| p.id == realm_b)
        .expect("realm_b present");
    assert!(pa.relations.contains(&(realm_b, Relation::Rival)));
    assert!(pb.relations.contains(&(realm_a, Relation::Rival)));
    assert!(pa.relations.contains(&(fallen, Relation::SuccessorOf)));
    assert!(
        pa.contested.contains(&keep.id),
        "contested keep marked contested"
    );
    assert!(
        !pa.controlled.contains(&ruin.id),
        "ruined place must not be controlled"
    );
    // Predecessor claimed region 1 ([400k..800k]) should be covered by pa.claim.
    assert!(
        geometry_contains(&pa.claim, [600_000., 300_000.]),
        "successor claim should cover fallen predecessor region"
    );
}

/// Three sea-trading merchant city-states federate into a maritime League headed by the
/// wealthiest port, with `Relation::Member` on the other ports.
#[test]
fn city_states_federate_into_maritime_league_by_trade_value() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 1_200_000., 600_000.);
    let natural = NaturalRegions {
        regions: vec![rect_region("coast", frame, Wetness::Humid, 800., 500.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let folk = make_folk(
        "sailors",
        [200_000., 300_000.],
        Governance::Merchants,
        Pattern::Urban,
        0.8,
    );
    let cultures = Cultures {
        folk: vec![folk.clone()],
        lands: vec![LandExtent {
            culture: folk.id,
            geometry: rectangle(frame),
            area_km2: 720_000.,
        }],
        ..Default::default()
    };
    let p1 = make_settlement(
        "port-grand",
        [200_000., 300_000.],
        Order::City,
        120_000,
        folk.id,
        None,
        SettlementRole::Port,
        PlaceStatus::Living,
    );
    let p2 = make_settlement(
        "port-mid",
        [550_000., 300_000.],
        Order::City,
        60_000,
        folk.id,
        None,
        SettlementRole::Port,
        PlaceStatus::Living,
    );
    let p3 = make_settlement(
        "port-east",
        [900_000., 300_000.],
        Order::City,
        45_000,
        folk.id,
        None,
        SettlementRole::Port,
        PlaceStatus::Living,
    );
    let settlements = Settlements {
        centers: vec![p1.clone(), p2.clone(), p3.clone()],
        ..Default::default()
    };
    let economy = Economy {
        livelihoods: vec![Livelihood {
            settlement: p1.id,
            center: p1.center,
            trade: Trade::Transport,
            secondary: Trade::Fish,
            prosperity: 0.9,
            practices: vec![],
            exports: vec![Good::Cloth],
            imports: vec![Good::Grain],
            transit: 400.,
        }],
        exchanges: vec![
            Exchange {
                id: Id::from_name("ex1"),
                from: p1.id,
                to: p2.id,
                cargo: Good::Cloth,
                volume: 40.,
                mode: Mode::Sea,
            },
            Exchange {
                id: Id::from_name("ex2"),
                from: p2.id,
                to: p3.id,
                cargo: Good::Salt,
                volume: 35.,
                mode: Mode::Sea,
            },
        ],
        traffic: vec![],
    };
    let realms = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &settlements,
        &WorkingLand::default(),
        &economy,
        &CraftProduct::default(),
        None,
        &RealmControls {
            fragmentation: 0.7,
            ..Default::default()
        },
        None,
    );
    let head = realms
        .polities
        .iter()
        .find(|p| p.capital == p1.id)
        .expect("grand port seated");
    assert_eq!(
        head.form,
        Form::League,
        "wealthiest port should head the League"
    );
    assert!(head.seats.contains(&p2.id) && head.seats.contains(&p3.id));
    let members = realms
        .polities
        .iter()
        .filter(|p| p.relations.contains(&(head.id, Relation::Member)))
        .count();
    assert_eq!(members, 2, "two other ports should be League members");
}

/// A capital standing beside a paired Veil door projects an enclave onto dry habitable
/// ground at the distant partner tear.
#[test]
fn veil_door_projects_polity_enclave_across_distant_lands() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 2_200_000., 600_000.);
    let natural = NaturalRegions {
        regions: vec![rect_region("world", frame, Wetness::Humid, 800., 0.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let folk = make_folk(
        "gate-folk",
        [250_000., 300_000.],
        Governance::Kingship,
        Pattern::Nucleated,
        0.,
    );
    let cultures = Cultures {
        folk: vec![folk.clone()],
        lands: vec![LandExtent {
            culture: folk.id,
            geometry: rectangle(frame),
            area_km2: 1_320_000.,
        }],
        ..Default::default()
    };
    let cap = make_settlement(
        "gate-cap",
        [250_000., 300_000.],
        Order::City,
        100_000,
        folk.id,
        None,
        SettlementRole::DoorPort,
        PlaceStatus::Living,
    );
    let settlements = Settlements {
        centers: vec![cap.clone()],
        ..Default::default()
    };
    let t_a = Id::from_name("door-a");
    let t_b = Id::from_name("door-b");
    let far_pt = [1_900_000., 300_000.];
    let veil = CraftProduct {
        tears: vec![
            Tear {
                id: t_a,
                point: [255_000., 300_000.],
                partner: Some(t_b),
                alternate: None,
            },
            Tear {
                id: t_b,
                point: far_pt,
                partner: Some(t_a),
                alternate: None,
            },
        ],
        ..Default::default()
    };
    let realms = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &settlements,
        &WorkingLand::default(),
        &Economy::default(),
        &veil,
        None,
        &RealmControls::default(),
        None,
    );
    let p = &realms.polities[0];
    assert_eq!(
        realms.holder(far_pt).map(|h| h.id),
        Some(p.id),
        "distant partner Veil door should fall inside polity enclave"
    );
    assert!(
        p.causes.iter().any(|c| c.kind == "veil-enclave"),
        "polity should record veil-enclave cause"
    );
}

/// Controls (`fragmentation`, `centralization`, `frontier`, `independent`, `allegiance`)
/// move outcomes monotonically and deterministically.
#[test]
fn controls_move_outcomes_monotonically() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 1_800_000., 700_000.);
    let natural = NaturalRegions {
        regions: vec![rect_region("continent", frame, Wetness::Humid, 800., 0.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let folk = make_folk(
        "realmfolk",
        [250_000., 350_000.],
        Governance::Kingship,
        Pattern::Nucleated,
        0.,
    );
    let cultures = Cultures {
        folk: vec![folk.clone()],
        lands: vec![LandExtent {
            culture: folk.id,
            geometry: rectangle(frame),
            area_km2: 1_260_000.,
        }],
        ..Default::default()
    };
    let s1 = make_settlement(
        "s1",
        [250_000., 350_000.],
        Order::City,
        90_000,
        folk.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Living,
    );
    let s2 = make_settlement(
        "s2",
        [850_000., 350_000.],
        Order::Town,
        50_000,
        folk.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Living,
    );
    let s3 = make_settlement(
        "s3",
        [1_450_000., 350_000.],
        Order::Town,
        45_000,
        folk.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Living,
    );
    let settlements = Settlements {
        centers: vec![s1.clone(), s2.clone(), s3.clone()],
        ..Default::default()
    };
    let veil = CraftProduct::default();

    // Fragmentation: low -> 1 kingdom, high -> more independent polities.
    let low_frag = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &settlements,
        &WorkingLand::default(),
        &Economy::default(),
        &veil,
        None,
        &RealmControls {
            fragmentation: 0.1,
            ..Default::default()
        },
        None,
    );
    let high_frag = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &settlements,
        &WorkingLand::default(),
        &Economy::default(),
        &veil,
        None,
        &RealmControls {
            fragmentation: 0.95,
            ..Default::default()
        },
        None,
    );
    assert!(
        high_frag.polities.len() > low_frag.polities.len(),
        "higher fragmentation should produce more polities: low={} high={}",
        low_frag.polities.len(),
        high_frag.polities.len()
    );

    // Centralization: higher centralization expands held territory area.
    let area_of = |r: &Realms| -> f64 {
        r.polities
            .iter()
            .map(|p| k.area(&p.territory).unwrap_or(0.) / 1e6)
            .sum()
    };
    let low_cent = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &settlements,
        &WorkingLand::default(),
        &Economy::default(),
        &veil,
        None,
        &RealmControls {
            fragmentation: 0.1,
            centralization: 0.1,
            ..Default::default()
        },
        None,
    );
    let high_cent = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &settlements,
        &WorkingLand::default(),
        &Economy::default(),
        &veil,
        None,
        &RealmControls {
            fragmentation: 0.1,
            centralization: 0.95,
            ..Default::default()
        },
        None,
    );
    assert!(
        area_of(&high_cent) > area_of(&low_cent) * 1.3,
        "higher centralization should widen territory: low={:.0} high={:.0}",
        area_of(&low_cent),
        area_of(&high_cent)
    );

    // Frontier: higher frontier expands claim area beyond territory.
    let claim_of = |r: &Realms| -> f64 {
        r.polities
            .iter()
            .map(|p| k.area(&p.claim).unwrap_or(0.) / 1e6)
            .sum()
    };
    let low_front = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &settlements,
        &WorkingLand::default(),
        &Economy::default(),
        &veil,
        None,
        &RealmControls {
            fragmentation: 0.1,
            frontier: 0.0,
            ..Default::default()
        },
        None,
    );
    let high_front = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &settlements,
        &WorkingLand::default(),
        &Economy::default(),
        &veil,
        None,
        &RealmControls {
            fragmentation: 0.1,
            frontier: 0.95,
            ..Default::default()
        },
        None,
    );
    assert!(
        claim_of(&high_front) > claim_of(&low_front) * 1.3,
        "higher frontier should widen claims: low={:.0} high={:.0}",
        claim_of(&low_front),
        claim_of(&high_front)
    );

    // Authored independent + allegiance controls.
    let forced = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &settlements,
        &WorkingLand::default(),
        &Economy::default(),
        &veil,
        None,
        &RealmControls {
            fragmentation: 0.1,
            independent: vec![s3.id],
            allegiance: [(s2.id, s3.id)].into_iter().collect(),
            ..Default::default()
        },
        None,
    );
    let p3 = forced
        .polities
        .iter()
        .find(|p| p.capital == s3.id)
        .expect("independent s3 became a polity");
    assert!(
        p3.controlled.contains(&s2.id),
        "allegiance should bind s2 to s3's polity"
    );
}

/// Every `"hold"` feature uses its described settlement's coordinates, never the capital's.
#[test]
fn hold_features_use_each_settlements_actual_coordinates() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 800_000., 500_000.);
    let natural = NaturalRegions {
        regions: vec![rect_region("valley", frame, Wetness::Humid, 800., 0.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let folk = make_folk(
        "valefolk",
        [200_000., 250_000.],
        Governance::Kingship,
        Pattern::Nucleated,
        0.,
    );
    let cultures = Cultures {
        folk: vec![folk.clone()],
        lands: vec![LandExtent {
            culture: folk.id,
            geometry: rectangle(frame),
            area_km2: 400_000.,
        }],
        ..Default::default()
    };
    let cap = make_settlement(
        "cap",
        [200_000., 250_000.],
        Order::City,
        90_000,
        folk.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Living,
    );
    let sub = make_settlement(
        "sub",
        [360_000., 290_000.],
        Order::Town,
        20_000,
        folk.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Living,
    );
    let settlements = Settlements {
        centers: vec![cap.clone(), sub.clone()],
        ..Default::default()
    };
    let realms = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &settlements,
        &WorkingLand::default(),
        &Economy::default(),
        &CraftProduct::default(),
        None,
        &RealmControls {
            fragmentation: 0.1,
            ..Default::default()
        },
        None,
    );
    let feats = realms.features();
    let sub_hold = feats
        .iter()
        .find(|f| f.kind == "hold" && f.attributes["describes"] == json!(sub.id))
        .expect("hold feature for sub town");
    let Geometry::Point { coordinates } = sub_hold.geometry else {
        panic!("hold feature must be a Point");
    };
    let p = xy(coordinates);
    assert!(
        (p[0] - sub.center[0]).abs() < 1. && (p[1] - sub.center[1]).abs() < 1.,
        "hold feature should sit at sub.center {:?}, got {:?}",
        sub.center,
        p
    );
}

/// Region inheritance preserves border-crossing parent polities even when the capital lies
/// outside the Region crop, clips territories cleanly, and assigns newly generated Region
/// settlements.
#[test]
fn region_inheritance_preserves_border_crossing_polity_and_assigns_region_towns() {
    let k = NativeGeos::new(0.001).unwrap();
    let world_frame = Bounds(0., 0., 1_200_000., 600_000.);
    let natural_world = NaturalRegions {
        regions: vec![rect_region("world", world_frame, Wetness::Humid, 800., 0.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let folk = make_folk(
        "folk",
        [200_000., 300_000.],
        Governance::Kingship,
        Pattern::Nucleated,
        0.,
    );
    let cultures = Cultures {
        folk: vec![folk.clone()],
        lands: vec![LandExtent {
            culture: folk.id,
            geometry: rectangle(world_frame),
            area_km2: 720_000.,
        }],
        ..Default::default()
    };
    let cap = make_settlement(
        "far-cap",
        [200_000., 300_000.],
        Order::City,
        120_000,
        folk.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Living,
    );
    let world_realms = run_realms(
        &k,
        world_frame,
        &natural_world,
        &cultures,
        &Settlements {
            centers: vec![cap.clone()],
            ..Default::default()
        },
        &WorkingLand::default(),
        &Economy::default(),
        &CraftProduct::default(),
        None,
        &RealmControls {
            fragmentation: 0.1,
            centralization: 0.85,
            ..Default::default()
        },
        None,
    );
    let parent_id = world_realms.polities[0].id;

    // Region crop sits east of the capital (excluding x=200k) while overlapping its territory.
    let reg_frame = Bounds(320_000., 150_000., 700_000., 450_000.);
    let natural_reg = NaturalRegions {
        regions: vec![rect_region("reg", reg_frame, Wetness::Humid, 800., 0.)],
        least_km2: 2_000.,
        bodies: vec![],
        links: vec![],
    };
    let village = make_settlement(
        "reg-town",
        [380_000., 300_000.],
        Order::Town,
        8_000,
        folk.id,
        None,
        SettlementRole::Market,
        PlaceStatus::Living,
    );
    let reg_realms = run_realms(
        &k,
        reg_frame,
        &natural_reg,
        &cultures,
        &Settlements {
            centers: vec![village.clone()],
            ..Default::default()
        },
        &WorkingLand::default(),
        &Economy::default(),
        &CraftProduct::default(),
        None,
        &RealmControls::default(),
        Some(&world_realms),
    );
    assert_eq!(
        reg_realms.polities.len(),
        1,
        "border-crossing polity must survive Region crop"
    );
    let rp = &reg_realms.polities[0];
    assert_eq!(rp.id, parent_id);
    assert!(
        rp.controlled.contains(&village.id),
        "Region town assigned to parent polity"
    );
    assert!(
        rp.seats.contains(&village.id),
        "Region Town promoted to regional seat"
    );
}

#[test]
fn city_state_on_unpeopled_coast_retains_territory_covering_its_capital() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 600_000., 400_000.);
    // Barren ice/polar coastal strip (0..75 km) where base_favour == 0, fertile plain east of x=75 km.
    let mut barren = rect_region(
        "polar-coast",
        Bounds(0., 0., 75_000., 400_000.),
        Wetness::Arid,
        80.,
        400.,
    );
    barren.character.relief = Relief::Ice;
    barren.character.warmth = Warmth::Polar;
    let fertile = rect_region(
        "inland-plain",
        Bounds(75_000., 0., 600_000., 400_000.),
        Wetness::Humid,
        850.,
        0.,
    );
    let natural = NaturalRegions {
        regions: vec![barren, fertile],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let folk = make_folk(
        "portfolk",
        [15_000., 200_000.],
        Governance::Merchants,
        Pattern::Urban,
        0.8,
    );
    let cultures = Cultures {
        folk: vec![folk.clone()],
        lands: vec![LandExtent {
            culture: folk.id,
            geometry: rectangle(frame),
            area_km2: 240_000.,
        }],
        ..Default::default()
    };
    let cap = make_settlement(
        "frostport",
        [15_000., 200_000.],
        Order::City,
        35_000,
        folk.id,
        None,
        SettlementRole::Port,
        PlaceStatus::Living,
    );
    let realms = run_realms(
        &k,
        frame,
        &natural,
        &cultures,
        &Settlements {
            centers: vec![cap.clone()],
            ..Default::default()
        },
        &WorkingLand::default(),
        &Economy::default(),
        &CraftProduct::default(),
        None,
        &RealmControls {
            fragmentation: 0.9,
            ..Default::default()
        },
        None,
    );
    let p = &realms.polities[0];
    let dist = k.distance(&p.territory, &point(cap.center)).unwrap();
    assert!(
        dist <= HOLD_SNAP_M,
        "polity territory must hold or border its own capital (dist={dist:.0} m)"
    );
    assert!(
        p.controlled.contains(&cap.id),
        "polity must control its own capital rather than forming a detached empty realm"
    );
}

fn ridge_terrain(frame: Bounds, mountain_box: Bounds) -> crate::elevation::Terrain {
    use crate::{
        continents::{LandOrigin, Landmass},
        elevation::{RegionalGrade, Terrain},
        landforms::Landforms,
        structure::Structure,
    };
    use std::sync::Arc;
    let pad = Bounds(
        frame.0 - 250_000.,
        frame.1 - 250_000.,
        frame.2 + 250_000.,
        frame.3 + 250_000.,
    );
    Terrain {
        earthworks: vec![],
        geography: None,
        sampling_metres: Some(4_000.),
        adaptive_multiplier: None,
        constructed: false,
        local: false,
        frame,
        footprint: None,
        wavelength: 120_000.,
        belt_width: None,
        seed: 7,
        roughness: 0.,
        continents: Arc::new(Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("inland"),
                origin: LandOrigin::default(),
                geometry: rectangle(pad),
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        }),
        structure: Arc::new(Structure {
            provinces: vec![],
            belts: vec![],
        }),
        forms: Arc::new(Landforms::default()),
        anchors: vec![],
        grades: vec![RegionalGrade {
            id: Id::from_name("spine"),
            outline: rectangle(mountain_box),
            height: 2_600.,
            feather: 24_000.,
        }],
        ..Terrain::default()
    }
}

fn trunk_river_network(a: Point, b: Point) -> WaterNetwork {
    use crate::hydrology::{Outlet, OutletKind, Reach};
    WaterNetwork {
        reaches: vec![Reach {
            id: Id::from_name("trunk"),
            pinned: false,
            downstream: None,
            outlet: Outlet {
                id: Id::from_name("mouth"),
                kind: OutletKind::Ocean,
                position: a,
            },
            geometry: Geometry::LineString {
                coordinates: vec![Position::XY(b), Position::XY(a)],
            },
            contributing_area_m2: 1.8e11,
            runoff_m3_s: 1_500.,
            perennial: true,
            width_m: 220.,
            depth_m: 4.5,
            stages_m: [110., 90.],
            slope: 0.0004,
            metric: false,
        }],
        ..Default::default()
    }
}

/// Inside a single uniform `Plain` `NaturalRegion`, continuous `Terrain` mountain ridges,
/// major `WaterNetwork` river crossings, and settled `WorkingLand` river valleys deform a
/// Kingdom's territory and claim into strongly non-circular frontiers.
#[test]
fn realm_territory_and_claim_arrest_at_mountain_ridge_and_elongate_along_river_valley() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 800_000., 800_000.);
    let outline = rectangle(frame);
    let natural = NaturalRegions {
        regions: vec![rect_region("plain", frame, Wetness::Humid, 850., 0.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let cap_pt = [420_000., 405_000.];
    let terrain = ridge_terrain(frame, Bounds(475_000., -100_000., 625_000., 900_000.));
    let water = trunk_river_network([0., 388_000.], [560_000., 388_000.]);
    let valley = Bounds(30_000., 390_000., 435_000., 435_000.);
    let working = WorkingLand {
        tracts: vec![Tract {
            id: Id::from_name("valley-fields"),
            settlement: Id::from_name("capital"),
            use_kind: LandUse::Arable,
            geometry: rectangle(valley),
            intensity: 0.9,
            access: [250_000., 408_000.],
            crops: vec![],
        }],
        tract_meta: vec![TractMeta {
            bounds: valley,
            area_km2: 18_225.,
            rural_folk: 35_000.,
        }],
        ..Default::default()
    };
    let folk = make_folk(
        "valefolk",
        cap_pt,
        Governance::Kingship,
        Pattern::Nucleated,
        0.,
    );
    let cultures = Cultures {
        folk: vec![folk.clone()],
        lands: vec![LandExtent {
            culture: folk.id,
            geometry: outline.clone(),
            area_km2: 640_000.,
        }],
        ..Default::default()
    };
    let settlements = Settlements {
        centers: vec![make_settlement(
            "capital",
            cap_pt,
            Order::City,
            95_000,
            folk.id,
            None,
            SettlementRole::Market,
            PlaceStatus::Living,
        )],
        ..Default::default()
    };
    let veil = CraftProduct::default();
    let magic = empty_magic(&veil);
    let realms = Realms::generate(
        &RealmsInputs {
            kernel: &k,
            frame,
            wrap: None,
            outline: &outline,
            detail: Detail::World,
            terrain: Some(&terrain),
            continents: &terrain.continents,
            natural: &natural,
            biomes: None,
            cover: None,
            wildlife: None,
            water: &water,
            magic: &magic,
            cultures: &cultures,
            chronicle: None,
            settlements: &settlements,
            working_land: &working,
            economy: &Economy::default(),
        },
        7,
        &RealmControls::default(),
        None,
    )
    .unwrap();

    let p = &realms.polities[0];
    let tb = k.bounds(&p.territory).unwrap();
    let west_reach = cap_pt[0] - tb.0;
    let east_reach = tb.2 - cap_pt[0];
    let north_reach = tb.3 - cap_pt[1];
    let south_reach = cap_pt[1] - tb.1;

    assert!(
        west_reach > 2.0 * east_reach,
        "territory must project >2x further down river valley than into 2600m mountain wall: west={west_reach:.0} m east={east_reach:.0} m"
    );
    assert!(
        west_reach > 1.2 * north_reach,
        "settled river valley should elongate territory beyond unworked plain: west={west_reach:.0} m north={north_reach:.0} m"
    );
    assert!(
        north_reach > 1.2 * south_reach,
        "wide trunk river crossing should retard southward expansion: north={north_reach:.0} m south={south_reach:.0} m"
    );

    let beyond_crest = rectangle(Bounds(560_000., 0., 800_000., 800_000.));
    let claim_over_crest = k
        .overlay(&p.claim, &beyond_crest, Overlay::Intersection)
        .unwrap()
        .and_then(|g| k.area(&g).ok())
        .unwrap_or(0.)
        / 1e6;
    assert!(
        claim_over_crest < 1.0,
        "polity claim must also arrest against high mountain spine (area east of crest = {claim_over_crest:.1} km2)"
    );
}
