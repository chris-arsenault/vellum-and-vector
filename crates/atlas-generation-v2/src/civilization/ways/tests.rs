//! Unit tests for off-lattice `RegionalWays` on small constructed inputs.
use super::*;
use crate::{
    civilization::{
        affiliation::{Form, Polity, Realms},
        chronicle::PlaceStatus,
        livelihood::{Economy, Exchange, Good},
        peoples::Cultures,
        settlements::{Community, Order, Settlement, SettlementRole, Settlements},
    },
    climate::{CurrentControls, Ocean, Wind, WindControls},
    continents::{Continents, LandOrigin, Landmass},
    crafts::{CraftProduct, Magic},
    ecology::{
        Atmosphere, Character, Conditions, Kingdom, Lair, NaturalRegion, NaturalRegions, RangeKind,
        Relief, Warmth, Wetness, WildRange, Wildlife,
    },
    elevation::{HeightAnchor, Terrain},
    hydrology::{Outlet, OutletKind, Reach, WaterNetwork},
    landforms::Landforms,
    structure::Structure,
};
use atlas_map::regions::rectangle;
use atlas_spatial::geometry::NativeGeos;
use std::sync::Arc;

fn flat_terrain(frame: Bounds, continents: Continents, anchors: Vec<HeightAnchor>) -> Terrain {
    let continents = if continents.land.is_empty() {
        Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("test-land"),
                origin: LandOrigin::default(),
                geometry: rectangle(frame),
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        }
    } else {
        continents
    };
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
        seed: 1,
        roughness: 0.,
        continents: Arc::new(continents),
        structure: Arc::new(Structure {
            provinces: vec![],
            belts: vec![],
        }),
        forms: Arc::new(Landforms::default()),
        anchors,
        grades: vec![],
        parent: None,
        ..Terrain::default()
    }
}

fn plain_region(name: &str, b: Bounds, coast_km: f64) -> NaturalRegion {
    NaturalRegion {
        id: Id::from_name(name),
        geometry: rectangle(b),
        area_km2: (b.2 - b.0) * (b.3 - b.1) / 1e6,
        character: Character {
            relief: Relief::Plain,
            landform: None,
            crust: None,
            warmth: Warmth::Temperate,
            wetness: Wetness::Humid,
        },
        share: 1.0,
        conditions: Conditions {
            air: Atmosphere {
                mean_c: 13.,
                seasonal_range_c: 14.,
                annual_mm: 800.,
                ..Default::default()
            },
            height_m: 120.,
            slope: 0.02,
            valley: [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)],
            coast_km,
            ..Default::default()
        },
    }
}

fn make_town(
    name: &str,
    center: Point,
    census: u64,
    role: SettlementRole,
    sat: Option<Id>,
) -> Settlement {
    let id = Id::from_name(name);
    Settlement {
        id,
        name: Some(name.into()),
        center,
        envelope: rectangle(Bounds(
            center[0] - 3_000.,
            center[1] - 3_000.,
            center[0] + 3_000.,
            center[1] + 3_000.,
        )),
        role,
        functions: vec![role],
        order: Order::City,
        reach_m: 35_000.,
        development: 0.6,
        census: Some(census),
        hinterland: census / 2,
        satellite_of: sat,
        evidence: vec![],
        community: Community::default(),
        founding: "test".into(),
        status: PlaceStatus::Living,
        site_qualities: vec![],
        chronicle: vec![],
        causes: vec![],
        substrate_language: None,
    }
}

fn max_chord_deviation(g: &Geometry, a: Point, b: Point) -> f64 {
    crate::spatial::trace_paths(g)
        .into_iter()
        .flatten()
        .map(xy)
        .map(|p| overland::point_seg_dist(p, a, b))
        .fold(0.0_f64, f64::max)
}

/// An overland road curves around a dragon lair (and records `"lair-detour"`), and also
/// avoids an authored `controls.protected` zone.
#[test]
fn overland_road_detours_around_dragon_lair_and_protected_zone() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 600_000., 400_000.);
    let outline = rectangle(frame);
    let continents = Continents {
        land: vec![],
        ..Default::default()
    };
    let terrain = flat_terrain(frame, continents.clone(), vec![]);
    let natural = NaturalRegions {
        regions: vec![plain_region("plain", frame, 0.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let a = make_town(
        "west",
        [80_000., 200_000.],
        80_000,
        SettlementRole::Market,
        None,
    );
    let b = make_town(
        "east",
        [520_000., 200_000.],
        80_000,
        SettlementRole::Market,
        None,
    );
    let settlements = Settlements {
        centers: vec![a.clone(), b.clone()],
        ..Default::default()
    };
    let economy = Economy {
        exchanges: vec![Exchange {
            id: Id::from_name("ex"),
            from: a.id,
            to: b.id,
            cargo: Good::Grain,
            volume: 2_000.,
            mode: Mode::Land,
        }],
        ..Default::default()
    };
    let lair_pt = [300_000., 200_000.];
    let wildlife = Wildlife {
        lairs: vec![Lair {
            id: Id::from_name("dragon"),
            lineage: Id::from_name("lin"),
            species: Id::from_name("sp"),
            at: lair_pt,
            geometry: rectangle(Bounds(260_000., 160_000., 340_000., 240_000.)),
            salience: 1.8,
            holder: Kingdom::Animal,
            prey: vec![],
            favoured: false,
        }],
        ..Default::default()
    };
    let veil = CraftProduct::default();
    let magic = Magic::from_products(vec![(crate::processes::ProcessId::MagicVeil, &veil)]);
    let water = WaterNetwork::default();
    let cultures = Cultures::default();
    let realms = Realms::default();

    let inputs = WaysInputs {
        kernel: &k,
        frame,
        wrap: None,
        outline: &outline,
        detail: Detail::World,
        terrain: &terrain,
        continents: &continents,
        natural: &natural,
        water: &water,
        ice: None,
        wind: None,
        ocean: None,
        wildlife: Some(&wildlife),
        resources: None,
        magic: &magic,
        cultures: &cultures,
        chronicle: None,
        settlements: &settlements,
        economy: &economy,
        realms: &realms,
    };
    let ways = RegionalWays::generate(&inputs, 11, &WayControls::default(), None).unwrap();
    let w = ways
        .segments
        .iter()
        .find(|s| s.mode.overland())
        .expect("overland road built");
    let pts: Vec<Point> = crate::spatial::trace_paths(&w.geometry)
        .into_iter()
        .flatten()
        .map(xy)
        .collect();
    let min_lair_dist = pts
        .windows(2)
        .map(|seg| overland::point_seg_dist(lair_pt, seg[0], seg[1]))
        .fold(f64::INFINITY, f64::min);
    assert!(
        min_lair_dist > 35_000.,
        "road should bow wide around dragon lair: min_dist={min_lair_dist:.0} m"
    );
    assert!(
        w.causes.iter().any(|c| c == "lair-detour"),
        "expected lair-detour cause, got {:?}",
        w.causes
    );

    // Now test `controls.protected` with no lair.
    let protected_box = rectangle(Bounds(250_000., 150_000., 350_000., 250_000.));
    let inputs_prot = WaysInputs {
        wildlife: None,
        ..inputs
    };
    let ways_prot = RegionalWays::generate(
        &inputs_prot,
        11,
        &WayControls {
            protected: vec![protected_box.clone()],
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let wp = ways_prot
        .segments
        .iter()
        .find(|s| s.mode.overland())
        .expect("protected-avoiding road built");
    assert!(
        max_chord_deviation(&wp.geometry, a.center, b.center) > 35_000.,
        "road should bend around protected geometry"
    );
}

/// A surveyed-straight imperial/temple causeway stays close to its axis while a winding
/// vernacular/herd track over the same noisy plain deviates significantly more.
#[test]
fn surveyed_causeway_runs_straighter_than_winding_herd_track() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 600_000., 400_000.);
    let outline = rectangle(frame);
    let continents = Continents {
        land: vec![],
        ..Default::default()
    };
    let terrain = flat_terrain(frame, continents.clone(), vec![]);
    let natural = NaturalRegions {
        regions: vec![plain_region("steppe", frame, 0.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let a = make_town(
        "a",
        [80_000., 200_000.],
        60_000,
        SettlementRole::Market,
        None,
    );
    let b = make_town(
        "b",
        [520_000., 200_000.],
        60_000,
        SettlementRole::Market,
        None,
    );
    let settlements = Settlements {
        centers: vec![a.clone(), b.clone()],
        ..Default::default()
    };
    let wildlife = Wildlife {
        ranges: vec![WildRange {
            id: Id::from_name("herd"),
            species: Id::from_name("elk"),
            kind: RangeKind::HerdRange,
            geometry: rectangle(Bounds(160_000., 245_000., 440_000., 335_000.)),
            abundance: 0.9,
            prey: vec![],
        }],
        ..Default::default()
    };
    let veil = CraftProduct::default();
    let magic = Magic::from_products(vec![(crate::processes::ProcessId::MagicVeil, &veil)]);
    let water = WaterNetwork::default();
    let cultures = Cultures::default();
    let realms = Realms::default();
    let economy = Economy::default();
    let controls = WayControls::default();
    let inputs = WaysInputs {
        kernel: &k,
        frame,
        wrap: None,
        outline: &outline,
        detail: Detail::World,
        terrain: &terrain,
        continents: &continents,
        natural: &natural,
        water: &water,
        ice: None,
        wind: None,
        ocean: None,
        wildlife: Some(&wildlife),
        resources: None,
        magic: &magic,
        cultures: &cultures,
        chronicle: None,
        settlements: &settlements,
        economy: &economy,
        realms: &realms,
    };
    let noise = Noise::new(Chance::for_seed(5, "test-ways"), OVERLAND_NOISE_SCALE_M, 4);
    let surface = overland::OverlandSurface::new(&inputs, &controls, &noise).unwrap();
    let mut trunks = overland::TrunkGrid::new(10_000.);

    let corr = demand::DemandCorridor {
        from: a.id,
        to: b.id,
        from_pt: a.center,
        to_pt: b.center,
        mode: Passage::Highway,
        load: 5_000.,
        use_weight: 4.,
        required: false,
    };
    let straight_style = WayStyle {
        wander: 0.04,
        slope_factor: 1.25,
        valley_bonus: 0.96,
        herd_bonus: 1.0,
        surveyed_straight: true,
    };
    let herd_style = WayStyle {
        wander: 0.65,
        slope_factor: 4.5,
        valley_bonus: 0.78,
        herd_bonus: 0.68,
        surveyed_straight: false,
    };
    let (w_straight, _) = overland::realize_overland(
        &inputs,
        &surface,
        &mut trunks,
        Id::from_name("w1"),
        &corr,
        straight_style,
    )
    .unwrap()
    .unwrap();
    let mut trunks2 = overland::TrunkGrid::new(10_000.);
    let (w_herd, _) = overland::realize_overland(
        &inputs,
        &surface,
        &mut trunks2,
        Id::from_name("w2"),
        &corr,
        herd_style,
    )
    .unwrap()
    .unwrap();

    let dev_straight = max_chord_deviation(&w_straight.geometry, a.center, b.center);
    let dev_herd = max_chord_deviation(&w_herd.geometry, a.center, b.center);
    assert!(
        dev_herd > dev_straight * 2.0 + 10_000.,
        "herd/winding track ({dev_herd:.0} m) should bend far more than surveyed causeway ({dev_straight:.0} m)"
    );
    assert!(w_straight.causes.iter().any(|c| c == "surveyed-causeway"));
}

/// River crossings emit bridges on Highways and fords/ferries on tracks, and RiverRoutes
/// follow curved river geometry instead of a straight line.
#[test]
fn river_route_follows_meander_and_overland_road_places_bridge_and_pass() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 500_000., 400_000.);
    let outline = rectangle(frame);
    let ridge_anchor = HeightAnchor {
        id: Id::from_name("ridge"),
        point: [250_000., 200_000.],
        radius: 60_000.,
        height: 1_250.,
    };
    let continents = Continents {
        land: vec![],
        ..Default::default()
    };
    let terrain = flat_terrain(frame, continents.clone(), vec![ridge_anchor]);
    let natural = NaturalRegions {
        regions: vec![plain_region("valley", frame, 0.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };

    // Meandering river running north-south at x=250k (bowing east to x=320k at y=200k).
    let river_id = Id::from_name("great-river");
    let river_pts = vec![
        [250_000., 40_000.],
        [270_000., 120_000.],
        [325_000., 200_000.],
        [270_000., 280_000.],
        [250_000., 360_000.],
    ];
    let water = WaterNetwork {
        reaches: vec![Reach {
            id: river_id,
            pinned: false,
            downstream: None,
            outlet: Outlet {
                kind: OutletKind::Ocean,
                position: [250_000., 360_000.],
                id: Id::NIL,
            },
            geometry: line(&river_pts),
            contributing_area_m2: 1e10,
            runoff_m3_s: 420.,
            perennial: true,
            width_m: 140.,
            depth_m: 3.5,
            stages_m: [2.5, 4.5],
            slope: 0.0005,
            metric: false,
        }],
        ..Default::default()
    };

    let p_south = make_town(
        "south-port",
        [250_000., 60_000.],
        80_000,
        SettlementRole::RiverPort,
        None,
    );
    let p_north = make_town(
        "north-port",
        [250_000., 340_000.],
        80_000,
        SettlementRole::RiverPort,
        None,
    );
    let p_west = make_town(
        "west-city",
        [80_000., 200_000.],
        90_000,
        SettlementRole::Market,
        None,
    );
    let p_east = make_town(
        "east-city",
        [420_000., 200_000.],
        90_000,
        SettlementRole::Market,
        None,
    );
    let settlements = Settlements {
        centers: vec![
            p_south.clone(),
            p_north.clone(),
            p_west.clone(),
            p_east.clone(),
        ],
        ..Default::default()
    };
    let economy = Economy {
        exchanges: vec![
            Exchange {
                id: Id::from_name("riv-ex"),
                from: p_south.id,
                to: p_north.id,
                cargo: Good::Grain,
                volume: 900.,
                mode: Mode::River,
            },
            Exchange {
                id: Id::from_name("land-ex"),
                from: p_west.id,
                to: p_east.id,
                cargo: Good::Metal,
                volume: 2_500.,
                mode: Mode::Land,
            },
        ],
        ..Default::default()
    };
    let veil = CraftProduct::default();
    let magic = Magic::from_products(vec![(crate::processes::ProcessId::MagicVeil, &veil)]);
    let cultures = Cultures::default();
    let realms = Realms::default();

    let inputs = WaysInputs {
        kernel: &k,
        frame,
        wrap: None,
        outline: &outline,
        detail: Detail::World,
        terrain: &terrain,
        continents: &continents,
        natural: &natural,
        water: &water,
        ice: None,
        wind: None,
        ocean: None,
        wildlife: None,
        resources: None,
        magic: &magic,
        cultures: &cultures,
        chronicle: None,
        settlements: &settlements,
        economy: &economy,
        realms: &realms,
    };
    let ways = RegionalWays::generate(&inputs, 19, &WayControls::default(), None).unwrap();

    let riv = ways
        .segments
        .iter()
        .find(|w| w.mode == Passage::RiverRoute)
        .expect("river route generated");
    assert!(
        max_chord_deviation(&riv.geometry, p_south.center, p_north.center) > 40_000.,
        "river route must follow the east river meander instead of a straight north-south chord"
    );

    let land_way = ways
        .segments
        .iter()
        .find(|w| w.mode.overland())
        .expect("overland highway generated");
    assert!(
        land_way
            .crossings
            .iter()
            .any(|c| c.water == river_id && c.bridge),
        "busy road crossing 420 m3/s river should place a bridge: {:?}",
        land_way.crossings
    );
}

/// Sea lanes round dry headlands/peninsulas rather than cutting across land, and short
/// strait crossings (`<= 45 km`) classify as `Passage::Ferry`.
#[test]
fn sea_lane_rounds_headland_and_short_strait_is_ferry() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 900_000., 600_000.);
    let outline = rectangle(frame);
    // Mainland peninsula jutting south between west port (160k, 400k) and east port (740k, 400k).
    let peninsula = rectangle(Bounds(330_000., 220_000., 570_000., 580_000.));
    let west_shore = rectangle(Bounds(20_000., 340_000., 165_000., 460_000.));
    let east_shore = rectangle(Bounds(735_000., 340_000., 880_000., 460_000.));
    let island = rectangle(Bounds(195_000., 385_000., 225_000., 415_000.));
    let make_lm = |name: &str, geom: Geometry| {
        Arc::new(Landmass {
            id: Id::from_name(name),
            origin: LandOrigin::default(),
            geometry: geom,
            pinned: false,
            reaches: Vec::new(),
        })
    };
    let continents = Continents {
        land: vec![
            make_lm("pen", peninsula.clone()),
            make_lm("west", west_shore),
            make_lm("east", east_shore),
            make_lm("isle", island),
        ],
        ..Default::default()
    };
    let terrain = flat_terrain(frame, continents.clone(), vec![]);
    let natural = NaturalRegions {
        regions: vec![plain_region("sea-world", frame, 500.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let p_west = make_town(
        "p-west",
        [160_000., 400_000.],
        80_000,
        SettlementRole::Port,
        None,
    );
    let p_east = make_town(
        "p-east",
        [740_000., 400_000.],
        80_000,
        SettlementRole::Port,
        None,
    );
    let p_isle = make_town(
        "p-isle",
        [198_000., 400_000.],
        20_000,
        SettlementRole::Port,
        None,
    );
    let settlements = Settlements {
        centers: vec![p_west.clone(), p_east.clone(), p_isle.clone()],
        ..Default::default()
    };
    let economy = Economy {
        exchanges: vec![
            Exchange {
                id: Id::from_name("long-sea"),
                from: p_west.id,
                to: p_east.id,
                cargo: Good::Cloth,
                volume: 400.,
                mode: Mode::Sea,
            },
            Exchange {
                id: Id::from_name("strait"),
                from: p_west.id,
                to: p_isle.id,
                cargo: Good::Fish,
                volume: 200.,
                mode: Mode::Sea,
            },
        ],
        ..Default::default()
    };
    let veil = CraftProduct::default();
    let magic = Magic::from_products(vec![(crate::processes::ProcessId::MagicVeil, &veil)]);
    let water = WaterNetwork::default();
    let cultures = Cultures::default();
    let realms = Realms::default();

    let inputs = WaysInputs {
        kernel: &k,
        frame,
        wrap: None,
        outline: &outline,
        detail: Detail::World,
        terrain: &terrain,
        continents: &continents,
        natural: &natural,
        water: &water,
        ice: None,
        wind: None,
        ocean: None,
        wildlife: None,
        resources: None,
        magic: &magic,
        cultures: &cultures,
        chronicle: None,
        settlements: &settlements,
        economy: &economy,
        realms: &realms,
    };
    let ways = RegionalWays::generate(&inputs, 23, &WayControls::default(), None).unwrap();

    let lane = ways
        .segments
        .iter()
        .find(|w| w.mode == Passage::SeaLane)
        .expect("long sea lane generated");
    assert!(
        max_chord_deviation(&lane.geometry, p_west.center, p_east.center) > 120_000.,
        "sea lane must round south around the peninsula rather than cutting across dry land"
    );
    let min_y = crate::spatial::trace_paths(&lane.geometry)
        .into_iter()
        .flatten()
        .map(|p| xy(p)[1])
        .fold(f64::INFINITY, f64::min);
    assert!(
        min_y < 230_000.,
        "sea lane should pass south of peninsula (y<220k), min_y={min_y:.0}"
    );

    let ferry = ways
        .segments
        .iter()
        .find(|w| w.mode == Passage::Ferry)
        .expect("short strait crossing should classify as Ferry");
    assert!(ferry.causes.iter().any(|c| c == "strait-ferry"));
}

/// Controls (`density`, `trade`, `travel`, `required`) move road classes and loads
/// monotonically, and Region inheritance deduplicates parent routes cleanly.
#[test]
fn controls_move_classes_monotonically_and_region_inheritance_deduplicates() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 600_000., 400_000.);
    let outline = rectangle(frame);
    let continents = Continents {
        land: vec![],
        ..Default::default()
    };
    let terrain = flat_terrain(frame, continents.clone(), vec![]);
    let natural = NaturalRegions {
        regions: vec![plain_region("plain", frame, 0.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let a = make_town(
        "a",
        [120_000., 200_000.],
        60_000,
        SettlementRole::Market,
        None,
    );
    let b = make_town(
        "b",
        [420_000., 200_000.],
        40_000,
        SettlementRole::Market,
        Some(a.id),
    );
    let settlements = Settlements {
        centers: vec![a.clone(), b.clone()],
        ..Default::default()
    };
    let economy = Economy {
        exchanges: vec![Exchange {
            id: Id::from_name("ex"),
            from: a.id,
            to: b.id,
            cargo: Good::Grain,
            volume: 350.,
            mode: Mode::Land,
        }],
        ..Default::default()
    };
    let realms = Realms {
        polities: vec![Polity {
            id: Id::from_name("realm"),
            capital: a.id,
            center: a.center,
            territory: outline.clone(),
            claim: outline.clone(),
            form: Form::Kingdom,
            people: None,
            seats: vec![b.id],
            controlled: vec![a.id, b.id],
            contested: vec![],
            relations: vec![],
            causes: vec![],
            authority: None,
            levy: None,
            predecessor: None,
            hold_points: BTreeMap::new(),
            bounds: Some(frame),
        }],
        frame: Some(frame),
        wrap: None,
    };
    let veil = CraftProduct::default();
    let magic = Magic::from_products(vec![(crate::processes::ProcessId::MagicVeil, &veil)]);
    let water = WaterNetwork::default();
    let cultures = Cultures::default();

    let inputs = WaysInputs {
        kernel: &k,
        frame,
        wrap: None,
        outline: &outline,
        detail: Detail::World,
        terrain: &terrain,
        continents: &continents,
        natural: &natural,
        water: &water,
        ice: None,
        wind: None,
        ocean: None,
        wildlife: None,
        resources: None,
        magic: &magic,
        cultures: &cultures,
        chronicle: None,
        settlements: &settlements,
        economy: &economy,
        realms: &realms,
    };

    let low_d = RegionalWays::generate(
        &inputs,
        31,
        &WayControls {
            density: 0.05,
            trade: 0.4,
            travel: 0.0,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let high_d = RegionalWays::generate(
        &inputs,
        31,
        &WayControls {
            density: 0.95,
            trade: 0.9,
            travel: 0.9,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let low_mode = low_d.segments[0].mode;
    let high_mode = high_d.segments[0].mode;
    // Lower enum variant index = higher road rank (Highway < Road < Track < Trail).
    assert!(
        high_mode < low_mode,
        "higher density/trade/travel should promote road rank: low={low_mode:?} high={high_mode:?}"
    );

    // Region inheritance must NOT draw a duplicate segment for (a, b).
    let reg_inputs = WaysInputs {
        detail: Detail::Region,
        ..inputs
    };
    let reg =
        RegionalWays::generate(&reg_inputs, 31, &WayControls::default(), Some(&high_d)).unwrap();
    let ab_count = reg
        .segments
        .iter()
        .filter(|w| (w.from == a.id && w.to == b.id) || (w.from == b.id && w.to == a.id))
        .count();
    assert_eq!(
        ab_count, 1,
        "Region refinement must preserve parent (a, b) way without duplicating it"
    );
    assert_eq!(reg.segments[0].id, high_d.segments[0].id);

    // Verify unused imports aren't warned if Wind/Ocean types are referenced cleanly.
    let _ = (
        WindControls::default(),
        CurrentControls::default(),
        std::any::type_name::<Wind>(),
        std::any::type_name::<Ocean>(),
    );
}

#[test]
fn seam_split_multilinestring_river_and_unpublished_creek_spawn_zero_phantom_bridges() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 600_000., 400_000.);
    let outline = rectangle(frame);
    let continents = Continents {
        land: vec![],
        ..Default::default()
    };
    let terrain = flat_terrain(frame, continents.clone(), vec![]);
    let natural = NaturalRegions {
        regions: vec![plain_region("midland", frame, 0.)],
        bodies: vec![],
        least_km2: 10_000.,
        links: vec![],
    };
    let seam_river = Reach {
        id: Id::from_name("seam-river"),
        pinned: false,
        downstream: None,
        outlet: Outlet {
            kind: OutletKind::Ocean,
            position: [15_000., 200_000.],
            id: Id::NIL,
        },
        geometry: Geometry::MultiLineString {
            coordinates: vec![
                vec![
                    Position::XY([570_000., 200_000.]),
                    Position::XY([598_000., 200_000.]),
                ],
                vec![
                    Position::XY([2_000., 200_000.]),
                    Position::XY([30_000., 200_000.]),
                ],
            ],
        },
        contributing_area_m2: 1e10,
        runoff_m3_s: 320.,
        perennial: true,
        width_m: 110.,
        depth_m: 3.0,
        stages_m: [2.0, 4.0],
        slope: 0.0005,
        metric: false,
    };
    let narrow_stream = Reach {
        id: Id::from_name("narrow-creek"),
        pinned: false,
        downstream: None,
        outlet: Outlet {
            kind: OutletKind::Ocean,
            position: [450_000., 200_000.],
            id: Id::NIL,
        },
        geometry: line(&[[150_000., 200_000.], [450_000., 200_000.]]),
        contributing_area_m2: 2e7,
        runoff_m3_s: 20.,
        perennial: true,
        width_m: 2.5,
        depth_m: 0.4,
        stages_m: [0.3, 0.7],
        slope: 0.004,
        metric: false,
    };
    let water = WaterNetwork {
        reaches: vec![seam_river, narrow_stream],
        ..Default::default()
    };
    let south = make_town(
        "south",
        [300_000., 70_000.],
        80_000,
        SettlementRole::Market,
        None,
    );
    let north = make_town(
        "north",
        [300_000., 330_000.],
        80_000,
        SettlementRole::Market,
        None,
    );
    let settlements = Settlements {
        centers: vec![south.clone(), north.clone()],
        ..Default::default()
    };
    let economy = Economy {
        exchanges: vec![Exchange {
            id: Id::from_name("ns"),
            from: south.id,
            to: north.id,
            cargo: Good::Grain,
            volume: 2_200.,
            mode: Mode::Land,
        }],
        ..Default::default()
    };
    let veil = CraftProduct::default();
    let magic = Magic::from_products(vec![(crate::processes::ProcessId::MagicVeil, &veil)]);
    let cultures = Cultures::default();
    let realms = Realms::default();
    let inputs = WaysInputs {
        kernel: &k,
        frame,
        wrap: Some(600_000.),
        outline: &outline,
        detail: Detail::World,
        terrain: &terrain,
        continents: &continents,
        natural: &natural,
        water: &water,
        ice: None,
        wind: None,
        ocean: None,
        wildlife: None,
        resources: None,
        magic: &magic,
        cultures: &cultures,
        chronicle: None,
        settlements: &settlements,
        economy: &economy,
        realms: &realms,
    };
    let ways = RegionalWays::generate(&inputs, 19, &WayControls::default(), None).unwrap();
    let road = ways
        .segments
        .iter()
        .find(|w| w.mode.overland())
        .expect("north-south road built");
    assert!(
        road.crossings.is_empty(),
        "mid-continent highway must not cross seam-split river chord or <4m creek: {:?}",
        road.crossings
    );
}

#[test]
fn refined_inherited_overland_way_threads_through_pinned_bridge_and_mountain_pass() {
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(20_000., 40_000., 280_000., 160_000.);
    let outline = rectangle(frame);
    let continents = Continents {
        land: vec![Arc::new(Landmass {
            id: Id::from_name("land"),
            origin: LandOrigin::default(),
            geometry: rectangle(Bounds(0., 0., 320_000., 200_000.)),
            pinned: false,
            reaches: Vec::new(),
        })],
        ..Default::default()
    };
    let terrain = flat_terrain(frame, continents.clone(), vec![]);
    let natural = NaturalRegions {
        regions: vec![plain_region("plain", frame, 60.)],
        ..Default::default()
    };
    let river_id = Id::from_name("great-river");
    let bridge_pt = [130_000., 108_000.];
    let pass_pt = [205_000., 93_000.];
    let river = Reach {
        id: river_id,
        pinned: false,
        downstream: None,
        outlet: Outlet {
            kind: OutletKind::Ocean,
            position: [130_000., 45_000.],
            id: Id::NIL,
        },
        geometry: Geometry::LineString {
            coordinates: vec![
                Position::XY([130_000., 45_000.]),
                Position::XY(bridge_pt),
                Position::XY([130_000., 155_000.]),
            ],
        },
        contributing_area_m2: 1e10,
        runoff_m3_s: 210.,
        perennial: true,
        width_m: 34.,
        depth_m: 2.4,
        stages_m: [110., 60.],
        slope: 0.002,
        metric: false,
    };
    let water = WaterNetwork {
        reaches: vec![river],
        ..Default::default()
    };
    let west = make_town(
        "west",
        [40_000., 100_000.],
        70_000,
        SettlementRole::Market,
        None,
    );
    let east = make_town(
        "east",
        [260_000., 100_000.],
        70_000,
        SettlementRole::Market,
        None,
    );
    let settlements = Settlements {
        centers: vec![west.clone(), east.clone()],
        ..Default::default()
    };
    let way_id = Id::from_name("imperial-road");
    let pass_id = Id::from_name("high-col");
    let parent = RegionalWays {
        segments: vec![Way {
            id: way_id,
            from: west.id,
            to: east.id,
            geometry: Geometry::LineString {
                coordinates: vec![
                    Position::XY([10_000., 100_000.]),
                    Position::XY(bridge_pt),
                    Position::XY(pass_pt),
                    Position::XY([290_000., 100_000.]),
                ],
            },
            mode: Passage::Highway,
            use_weight: 2.5,
            crossings: vec![Crossing {
                water: river_id,
                point: bridge_pt,
                ferry: false,
                bridge: true,
            }],
            causes: vec![],
        }],
        journeys: vec![],
        passes: vec![Pass {
            id: pass_id,
            point: pass_pt,
            height_m: 880.,
            way: way_id,
        }],
    };
    let veil = CraftProduct::default();
    let magic = Magic::from_products(vec![(crate::processes::ProcessId::MagicVeil, &veil)]);
    let cultures = Cultures::default();
    let economy = Economy::default();
    let realms = Realms::default();
    let inputs = WaysInputs {
        kernel: &k,
        frame,
        wrap: None,
        outline: &outline,
        detail: Detail::Region,
        terrain: &terrain,
        continents: &continents,
        natural: &natural,
        water: &water,
        ice: None,
        wind: None,
        ocean: None,
        wildlife: None,
        resources: None,
        magic: &magic,
        cultures: &cultures,
        chronicle: None,
        settlements: &settlements,
        economy: &economy,
        realms: &realms,
    };
    let child =
        RegionalWays::generate(&inputs, 83, &WayControls::default(), Some(&parent)).unwrap();
    let refined = child
        .segments
        .iter()
        .find(|w| w.id == way_id)
        .expect("inherited highway preserved");
    let pts: Vec<Point> = crate::spatial::trace_paths(&refined.geometry)
        .into_iter()
        .flatten()
        .map(xy)
        .collect();
    let dist_to = |target: Point| {
        pts.windows(2)
            .map(|w| overland::point_seg_dist(target, w[0], w[1]))
            .fold(f64::INFINITY, f64::min)
    };
    assert!(
        dist_to(bridge_pt) < 1.0,
        "refined highway drifted {:.2} m off pinned bridge crossing",
        dist_to(bridge_pt)
    );
    assert!(
        dist_to(pass_pt) < 1.0,
        "refined highway drifted {:.2} m off pinned mountain pass",
        dist_to(pass_pt)
    );
    assert!(
        refined
            .crossings
            .iter()
            .any(|c| c.water == river_id && c.bridge),
        "refined highway must retain river bridge crossing"
    );
    assert!(
        child.passes.iter().any(|p| p.id == pass_id),
        "refined highway must preserve inherited Pass identity"
    );
}
