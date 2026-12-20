//! Unit tests for off-lattice `Economy` on small constructed inputs.
use super::*;
use crate::materials::Commodity;
use crate::{
    civilization::{
        ancestries::Ancestry,
        chronicle::{ChronicleEvent, Era, EventKind, PlaceRole, PlaceStatus},
        peoples::{
            Building, Cultures, Folk, FolkRank, Governance, Kinship, LandExtent, Pattern, Practice,
            Rite, Ways,
        },
        provisioning::{LandUse, Tract, TractMeta, WorkingLand},
        settlements::{Order, RuralZone, Settlement, SettlementRole, Settlements},
    },
    crafts::{Craft, CraftProduct, Landscape, LandscapeKind, Magic, Tear},
    ecology::{
        Atmosphere, Biota, Character, Conditions, Dispersal, Edge, Form, Grouping, Kingdom, Lair,
        Link, NaturalRegion, NaturalRegions, RangeKind, Relief, ResourceKind, ResourceSite,
        Resources, Role, Season, Species, Tolerance, Trait, Warmth, Wetness, WildRange, Wildlife,
    },
    hydrology::{Outlet, OutletKind, Reach, WaterNetwork},
    languages::Voice,
};
use atlas_catalogue::Closed;
use atlas_map::regions::rectangle;
use atlas_spatial::geometry::NativeGeos;

fn make_ways(gov: Governance, seafaring: f64, crafts: Vec<Practice>) -> Ways {
    Ways {
        livings: [0.55, 0.25, 0.12, 0.06, 0.02],
        pattern: Pattern::Nucleated,
        urbanism: 0.25,
        governance: gov,
        kinship: Kinship::Household,
        building: Building::Stone,
        rite: Rite::Burial,
        crafts,
        terraces: false,
        irrigation: false,
        seafaring,
    }
}

fn rect_region(name: &str, b: Bounds, coast_km: f64) -> NaturalRegion {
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
            wetness: Wetness::Humid,
        },
        share: 1.0,
        conditions: Conditions {
            air: Atmosphere {
                mean_c: 13.,
                seasonal_range_c: 14.,
                annual_mm: 900.,
                ..Default::default()
            },
            height_m: 100.,
            slope: 0.02,
            valley: [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)],
            coast_km,
            floodplain: 0.1,
            ..Default::default()
        },
    }
}

struct EconomyFixture {
    frame: Bounds,
    natural: NaturalRegions,
    water: WaterNetwork,
    resources: Resources,
    wildlife: Wildlife,
    biota: Biota,
    fire: CraftProduct,
    pressure: CraftProduct,
    veil: CraftProduct,
    cultures: Cultures,
    settlements: Settlements,
    working_land: WorkingLand,
    port_id: Id,
    forge_id: Id,
    keep_id: Id,
    ruin_id: Id,
    pressure_port_id: Id,
    fire_vein_id: Id,
}

impl EconomyFixture {
    fn build(gov: Governance) -> Self {
        let frame = Bounds(0., 0., 2_200_000., 800_000.);
        let r0_b = Bounds(100_000., 100_000., 700_000., 700_000.);
        let r1_b = Bounds(700_000., 100_000., 1_300_000., 700_000.);
        let r2_b = Bounds(1_600_000., 100_000., 2_100_000., 700_000.);

        let natural = NaturalRegions {
            regions: vec![
                rect_region("west-coast", r0_b, 400.),
                rect_region("inland-forge", r1_b, 0.),
                rect_region("far-isle", r2_b, 0.),
            ],
            least_km2: 10_000.,
            links: vec![Link {
                a: 0,
                b: 1,
                length_m: 600_000.,
                edge: Edge::Landform,
                pass: [700_000., 400_000.],
                pass_m: 180.,
            }],
            bodies: vec![],
        };

        // Navigable river flowing west from inland-forge (950km) to west-coast port (250km).
        let water = WaterNetwork {
            reaches: vec![Reach {
                id: Id::from_name("trade-river"),
                pinned: false,
                downstream: None,
                outlet: Outlet {
                    id: Id::from_name("trade-river"),
                    kind: OutletKind::Ocean,
                    position: [250_000., 400_000.],
                },
                geometry: Geometry::LineString {
                    coordinates: vec![
                        Position::XY([950_000., 400_000.]),
                        Position::XY([250_000., 400_000.]),
                    ],
                },
                contributing_area_m2: 1e10,
                runoff_m3_s: 320.,
                perennial: true,
                width_m: 90.,
                depth_m: 2.4,
                stages_m: [140., 10.],
                slope: 0.001,
                metric: false,
            }],
            ..Default::default()
        };

        // Offshore upwelling fishing bank 120 km west of west-coast port + iron mine near forge.
        let resources = Resources {
            sites: vec![
                ResourceSite {
                    id: Id::from_name("offshore-bank"),
                    source: Id::from_name("upwelling"),
                    kind: ResourceKind::Fish,
                    geometry: rectangle(Bounds(90_000., 360_000., 130_000., 440_000.)),
                    grade: 0.9,
                    access: 0.9,
                    burial_m: 0.,
                    severity: 0.,
                    pinned: false,
                    commodity: None,
                    species: None,
                    episodic: false,
                    drawn: true,
                    setting: None,
                },
                ResourceSite {
                    id: Id::from_name("iron-lode"),
                    source: Id::from_name("fault"),
                    kind: ResourceKind::MineralVein,
                    geometry: rectangle(Bounds(920_000., 410_000., 970_000., 450_000.)),
                    grade: 0.95,
                    access: 0.9,
                    burial_m: 20.,
                    severity: 0.,
                    pinned: false,
                    commodity: Some(Commodity::Iron),
                    species: None,
                    episodic: false,
                    drawn: true,
                    setting: None,
                },
            ],
            ..Default::default()
        };

        let elk_id = Id::from_name("great-elk");
        let dragon_id = Id::from_name("red-wyrm");
        let biota = Biota {
            species: vec![
                Species {
                    id: elk_id,
                    lineage: elk_id,
                    band: None,
                    kingdom: Kingdom::Animal,
                    role: Role::Grazer,
                    form: Form::Walker,
                    leaf: None,
                    dispersal: Dispersal::Land,
                    grouping: Grouping::Herd,
                    season: Season::Resident,
                    size_m: 2.6,
                    traits: vec![],
                    tolerance: Tolerance {
                        winter_min_c: -30.,
                        summer_max_c: 30.,
                        water: [0.1, 2.0],
                        salinity_max: 0.5,
                        wet: false,
                    },
                    families: vec![],
                    arenas: vec![0],
                    abundance: 0.85,
                    counted: None,
                    origin: [1_150_000., 500_000.],
                    voice: None,
                    pinned: false,
                    favoured: false,
                },
                Species {
                    id: dragon_id,
                    lineage: dragon_id,
                    band: None,
                    kingdom: Kingdom::Animal,
                    role: Role::Predator,
                    form: Form::Flyer,
                    leaf: None,
                    dispersal: Dispersal::Flight,
                    grouping: Grouping::Solitary,
                    season: Season::Resident,
                    size_m: 18.,
                    traits: vec![Trait::Armoured, Trait::Hoarding, Trait::Healing],
                    tolerance: Tolerance {
                        winter_min_c: -40.,
                        summer_max_c: 60.,
                        water: [0.0, 2.0],
                        salinity_max: 1.0,
                        wet: false,
                    },
                    families: vec![],
                    arenas: vec![0],
                    abundance: 0.1,
                    counted: None,
                    origin: [1_220_000., 400_000.],
                    voice: None,
                    pinned: false,
                    favoured: false,
                },
            ],
            ..Default::default()
        };

        let wildlife = Wildlife {
            ranges: vec![WildRange {
                id: Id::from_name("elk-range"),
                species: elk_id,
                kind: RangeKind::HerdRange,
                geometry: rectangle(Bounds(1_050_000., 450_000., 1_220_000., 600_000.)),
                abundance: 0.85,
                prey: vec![],
            }],
            lairs: vec![Lair {
                id: Id::from_name("wyrm-lair"),
                lineage: dragon_id,
                species: dragon_id,
                at: [1_230_000., 380_000.],
                geometry: rectangle(Bounds(1_180_000., 340_000., 1_280_000., 440_000.)),
                salience: 1.0,
                holder: Kingdom::Animal,
                prey: vec![],
                favoured: true,
            }],
            ..Default::default()
        };

        let fire_vein_id = Id::from_name("active-fire-vein");
        let fire = CraftProduct {
            landscapes: vec![Landscape {
                id: fire_vein_id,
                source: Id::from_name("src-f"),
                carrier: Id::from_name("c-f"),
                kind: LandscapeKind::ActiveVein,
                geometry: rectangle(Bounds(930_000., 380_000., 970_000., 420_000.)),
                strength: 0.9,
                reach_m: 30_000.,
            }],
            ..Default::default()
        };
        let pressure = CraftProduct {
            landscapes: vec![Landscape {
                id: Id::from_name("fog-coast"),
                source: Id::from_name("src-p"),
                carrier: Id::from_name("c-p"),
                kind: LandscapeKind::FogCoast,
                geometry: rectangle(Bounds(1_820_000., 370_000., 1_880_000., 430_000.)),
                strength: 0.9,
                reach_m: 30_000.,
            }],
            ..Default::default()
        };
        // Paired Veil door connecting far-isle (1850km) ONLY to west-coast port (250km).
        let door_a = Id::from_name("door-a");
        let door_b = Id::from_name("door-b");
        let veil = CraftProduct {
            tears: vec![
                Tear {
                    id: door_a,
                    point: [255_000., 400_000.],
                    partner: Some(door_b),
                    alternate: None,
                },
                Tear {
                    id: door_b,
                    point: [1_855_000., 400_000.],
                    partner: Some(door_a),
                    alternate: None,
                },
            ],
            ..Default::default()
        };

        let fam = Id::from_name("fam-e");
        let folk_id = Id::from_name("folk-e");
        let ways = make_ways(
            gov,
            0.8,
            vec![
                Practice {
                    craft: Craft::Fire,
                    depth: 0.85,
                },
                Practice {
                    craft: Craft::Pressure,
                    depth: 0.85,
                },
            ],
        );
        let cultures = Cultures {
            folk: vec![Folk {
                id: folk_id,
                parent: None,
                rank: FolkRank::People,
                family: fam,
                ancestry: Ancestry::Human,
                origin: [500_000., 400_000.],
                voice: Voice::simple(crate::languages::BaseVoice::Costa, 1),
                ways,
                focus: None,
                name: None,
                branch: None,
                folk_kind: None,
                openness: 0.6,
                blended_from: vec![],
                cause: None,
                cause_id: Some(folk_id),
            }],
            frame: Some(frame),
            wrap: None,
            lands: vec![
                LandExtent {
                    culture: folk_id,
                    geometry: rectangle(Bounds(100_000., 100_000., 1_300_000., 700_000.)),
                    area_km2: 720_000.,
                },
                LandExtent {
                    culture: folk_id,
                    geometry: rectangle(r2_b),
                    area_km2: 300_000.,
                },
            ],
            ..Default::default()
        };

        let port_id = Id::from_name("west-port");
        let forge_id = Id::from_name("iron-forge");
        let keep_id = Id::from_name("wyrm-keep");
        let ruin_id = Id::from_name("fallen-citadel");
        let pressure_port_id = Id::from_name("veil-sounder");

        let mut port = Settlement::new(port_id, [250_000., 400_000.], point([250_000., 400_000.]));
        port.role = SettlementRole::Port;
        port.functions = vec![SettlementRole::Port, SettlementRole::Market];
        port.order = Order::Town;
        port.census = Some(14_000);
        port.development = 0.85;
        port.hinterland = 80_000;

        let mut forge =
            Settlement::new(forge_id, [950_000., 400_000.], point([950_000., 400_000.]));
        forge.role = SettlementRole::Forge;
        forge.functions = vec![
            SettlementRole::Forge,
            SettlementRole::Mining,
            SettlementRole::RiverPort,
        ];
        forge.order = Order::City;
        forge.census = Some(40_000);
        forge.development = 0.72;

        let mut keep = Settlement::new(
            keep_id,
            [1_180_000., 400_000.],
            point([1_180_000., 400_000.]),
        );
        keep.role = SettlementRole::Stronghold;
        keep.functions = vec![SettlementRole::Stronghold];
        keep.order = Order::Town;
        keep.status = PlaceStatus::Contested;
        keep.census = Some(5_000);
        keep.development = 0.55;

        let mut ruin = Settlement::new(
            ruin_id,
            [1_120_000., 360_000.],
            point([1_120_000., 360_000.]),
        );
        ruin.status = PlaceStatus::Ruined;
        ruin.census = None;
        ruin.chronicle = vec![ChronicleEvent {
            era: Era::Homelands,
            years_ago: 1_500,
            place: ruin_id,
            kind: EventKind::Founded {
                people: folk_id,
                role: PlaceRole::HomelandSeat,
            },
            summary: "Ancient seat".into(),
        }];

        let mut sounder = Settlement::new(
            pressure_port_id,
            [1_850_000., 400_000.],
            point([1_850_000., 400_000.]),
        );
        sounder.role = SettlementRole::Sounding;
        sounder.functions = vec![SettlementRole::Sounding, SettlementRole::DoorPort];
        sounder.order = Order::Town;
        sounder.census = Some(14_000);
        sounder.development = 0.65;

        let settlements = Settlements {
            centers: vec![port, forge, keep, ruin, sounder],
            zones: vec![
                RuralZone {
                    bounds: r0_b,
                    center: [400_000., 400_000.],
                    area_km2: 360_000.,
                    rural_km2: 20.,
                    market: Some(0),
                    region: Some(0),
                    geometry: rectangle(r0_b),
                },
                RuralZone {
                    bounds: r1_b,
                    center: [950_000., 400_000.],
                    area_km2: 360_000.,
                    rural_km2: 18.,
                    market: Some(1),
                    region: Some(1),
                    geometry: rectangle(r1_b),
                },
            ],
            frame: Some(frame),
            wrap: None,
            ..Default::default()
        };

        let grain_b = Bounds(800_000., 250_000., 1_050_000., 550_000.);
        let wood_b = Bounds(180_000., 250_000., 380_000., 550_000.);
        let working_land = WorkingLand {
            tracts: vec![
                Tract {
                    id: Id::from_name("forge-grain"),
                    settlement: forge_id,
                    geometry: rectangle(grain_b),
                    use_kind: LandUse::Arable,
                    intensity: 0.8,
                    access: [920_000., 400_000.],
                    crops: vec![],
                },
                Tract {
                    id: Id::from_name("port-wood"),
                    settlement: port_id,
                    geometry: rectangle(wood_b),
                    use_kind: LandUse::ManagedWood,
                    intensity: 0.75,
                    access: [280_000., 400_000.],
                    crops: vec![],
                },
            ],
            tract_meta: vec![
                TractMeta {
                    bounds: grain_b,
                    area_km2: 75_000.,
                    rural_folk: 350_000.,
                },
                TractMeta {
                    bounds: wood_b,
                    area_km2: 60_000.,
                    rural_folk: 90_000.,
                },
            ],
            frame: Some(frame),
            wrap: None,
            ..Default::default()
        };

        Self {
            frame,
            natural,
            water,
            resources,
            wildlife,
            biota,
            fire,
            pressure,
            veil,
            cultures,
            settlements,
            working_land,
            port_id,
            forge_id,
            keep_id,
            ruin_id,
            pressure_port_id,
            fire_vein_id,
        }
    }

    fn run(
        &self,
        k: &dyn SpatialKernel,
        controls: &EconomyControls,
        parent: Option<&Economy>,
    ) -> Economy {
        use crate::processes::ProcessId as P;
        let magic = Magic::from_products(vec![
            (P::MagicFire, &self.fire),
            (P::MagicPressure, &self.pressure),
            (P::MagicVeil, &self.veil),
        ]);
        let inputs = EconomyInputs {
            kernel: k,
            frame: self.frame,
            wrap: None,
            detail: Detail::World,
            natural: &self.natural,
            biomes: None,
            cover: None,
            wildlife: Some(&self.wildlife),
            biota: Some(&self.biota),
            water: &self.water,
            resources: &self.resources,
            magic: &magic,
            cultures: &self.cultures,
            chronicle: None,
            settlements: &self.settlements,
            working_land: &self.working_land,
        };
        Economy::generate(&inputs, 42, controls, parent).unwrap()
    }
}

#[test]
fn economy_wires_upstream_hooks_landscape_practices_ruins_and_charges_door_ban() {
    let k = NativeGeos::new(1.).unwrap();
    let f = EconomyFixture::build(Governance::Kingship);
    let e = f.run(&k, &EconomyControls::default(), None);

    // Ruined settlement receives NO active livelihood!
    assert!(
        e.livelihood(f.ruin_id).is_none(),
        "ruined places must not have active livelihoods"
    );

    // Forge practices record the REAL upstream Fire landscape ID (never s.id!).
    let forge = e.livelihood(f.forge_id).expect("forge livelihood");
    assert!(
        forge
            .practices
            .contains(&(OpportunityKind::Fire, f.fire_vein_id)),
        "practices must reference real upstream Landscape.id ({:?})",
        forge.practices
    );

    // Frontier keep near dragon lair, elk range, and fallen citadel exports MonsterSpoils/Remedies/AntlerHorn/Relics!
    let keep_exports: Vec<Good> = e
        .exchanges
        .iter()
        .filter(|x| x.from == f.keep_id)
        .map(|x| x.cargo)
        .collect();
    for expected in [
        Good::MonsterSpoils,
        Good::Remedies,
        Good::Relics,
        Good::AntlerHorn,
    ] {
        assert!(
            keep_exports.contains(&expected),
            "expected frontier keep to export {expected:?} (got {keep_exports:?})"
        );
    }

    // Offshore upwelling fishing bank supplies Fish to coastal port (exported inland!).
    assert!(
        e.exchanges
            .iter()
            .any(|x| x.from == f.port_id && x.cargo == Good::Fish),
        "coastal port should draw offshore upwelling fish bank and export Fish"
    );

    // River trade carries grain downstream from inland forge to west-coast port via Mode::River!
    assert!(
        e.exchanges
            .iter()
            .any(|x| x.from == f.forge_id && x.to == f.port_id && x.mode == Mode::River),
        "inland-to-coast river trade should travel by Mode::River"
    );

    // Pressure's Charges NEVER cross a Mode::Door Veil edge!
    assert!(
        !e.exchanges
            .iter()
            .any(|x| x.cargo == Good::Charges && x.mode == Mode::Door),
        "Good::Charges must never cross a Veil door"
    );
    assert!(
        !e.exchanges
            .iter()
            .any(|x| x.from == f.pressure_port_id && x.cargo == Good::Charges),
        "door-only sounder port must not export Charges through its Veil door"
    );
}

#[test]
fn economy_partners_route_traffic_and_controls_move_monotonically() {
    let k = NativeGeos::new(1.).unwrap();
    let f = EconomyFixture::build(Governance::Kingship);

    // Authored required partner routes through TradeGraph and generates real traffic.
    let with_partner = f.run(
        &k,
        &EconomyControls {
            partners: vec![(f.port_id, f.keep_id)],
            ..Default::default()
        },
        None,
    );
    assert!(with_partner
        .exchanges
        .iter()
        .any(|x| x.from == f.port_id && x.to == f.keep_id));
    assert!(!with_partner.traffic.is_empty());

    // exchange_reach increases total traded volume monotonically.
    let short_r = f.run(
        &k,
        &EconomyControls {
            exchange_reach: 0.05,
            ..Default::default()
        },
        None,
    );
    let long_r = f.run(
        &k,
        &EconomyControls {
            exchange_reach: 1.0,
            ..Default::default()
        },
        None,
    );
    let total_vol = |e: &Economy| -> f64 { e.exchanges.iter().map(|x| x.volume).sum() };
    assert!(total_vol(&long_r) > total_vol(&short_r));

    // prosperity increases mean prosperity monotonically.
    let poor = f.run(
        &k,
        &EconomyControls {
            prosperity: 0.15,
            ..Default::default()
        },
        None,
    );
    let rich = f.run(
        &k,
        &EconomyControls {
            prosperity: 0.85,
            ..Default::default()
        },
        None,
    );
    let mean_p = |e: &Economy| -> f64 {
        e.livelihoods.iter().map(|l| l.prosperity).sum::<f64>() / e.livelihoods.len() as f64
    };
    assert!(mean_p(&rich) > mean_p(&poor));

    // inequality widens prosperity spread; Council compresses inequality relative to Kingship.
    let flat = f.run(
        &k,
        &EconomyControls {
            inequality: 0.05,
            ..Default::default()
        },
        None,
    );
    let steep = f.run(
        &k,
        &EconomyControls {
            inequality: 0.95,
            ..Default::default()
        },
        None,
    );
    let spread = |e: &Economy| {
        let min = e
            .livelihoods
            .iter()
            .map(|l| l.prosperity)
            .fold(f64::INFINITY, f64::min);
        let max = e
            .livelihoods
            .iter()
            .map(|l| l.prosperity)
            .fold(0., f64::max);
        max - min
    };
    assert!(spread(&steep) > spread(&flat));
    let council =
        EconomyFixture::build(Governance::Council).run(&k, &EconomyControls::default(), None);
    let kingship = f.run(&k, &EconomyControls::default(), None);
    assert!(
        spread(&council) < spread(&kingship),
        "Council governance should compress inequality vs Kingship ({:.3} vs {:.3})",
        spread(&council),
        spread(&kingship)
    );

    // magical_craft increases magical craft trade volume monotonically.
    let low_m = f.run(
        &k,
        &EconomyControls {
            magical_craft: 0.0,
            ..Default::default()
        },
        None,
    );
    let high_m = f.run(
        &k,
        &EconomyControls {
            magical_craft: 1.0,
            ..Default::default()
        },
        None,
    );
    let magic_vol = |e: &Economy| -> f64 {
        e.exchanges
            .iter()
            .filter(|x| x.cargo.item().category == GoodCategory::Magic)
            .map(|x| x.volume)
            .sum()
    };
    assert!(magic_vol(&high_m) > magic_vol(&low_m));
}
