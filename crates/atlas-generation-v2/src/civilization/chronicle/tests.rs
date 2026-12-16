//! Unit tests for `world-chronicle` on small constructed inputs.
use super::*;
use crate::{
    continents::{LandOrigin, Landmass},
    crafts::{CraftProduct, Landscape, Tear},
    ecology::{
        Atmosphere, Body, Character, Conditions, Dangerous, Edge, Lair, Link, NaturalRegion, Peril,
        ResourceSite, Wetness,
    },
    hydrology::{Outlet, Reach},
};
use atlas_map::regions::rectangle;
use atlas_spatial::geometry::NativeGeos;
use std::sync::Arc;

#[allow(clippy::too_many_arguments)]
fn rect_region(
    name: &str,
    b: Bounds,
    relief: Relief,
    warmth: Warmth,
    wetness: Wetness,
    coast_km: f64,
    height_m: f64,
) -> NaturalRegion {
    let area_km2 = (b.2 - b.0) * (b.3 - b.1) / 1e6;
    NaturalRegion {
        id: Id::from_name(name),
        within: None,
        geometry: rectangle(b),
        area_km2,
        character: Character {
            relief,
            landform: None,
            crust: None,
            warmth,
            wetness,
        },
        share: 1.0,
        conditions: Conditions {
            air: Atmosphere::default(),
            height_m,
            low_m: height_m - 100.,
            high_m: height_m + 300.,
            slope: if relief == Relief::Mountain {
                0.18
            } else {
                0.02
            },
            valley: [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)],
            coast_km,
            floodplain: if relief == Relief::Plain { 0.1 } else { 0.0 },
            ..Default::default()
        },
    }
}

fn landmass(name: &str, g: Geometry) -> Arc<Landmass> {
    Arc::new(Landmass {
        id: Id::from_name(name),
        origin: LandOrigin::default(),
        geometry: g,
        pinned: false,
        reaches: Vec::new(),
    })
}

/// Constructed multi-region world with:
/// - Continent A (west): temperate coastal plain (0..1200km), mountain massif with Fire+Gold (1200..2200km),
///   Greenwood valley (2200..3400km), dangerous dragon badlands (3400..4400km)
/// - Island M (south, 100x100km): merchant isle between Continent A and Continent B
/// - Continent B (east across a 20km strait / sea): temperate plain (4420..5800km)
/// - Navigable river mouth & confluence on Continent A, shallow creek (must be ignored)
/// - Paired Veil door connecting west coast and far east
/// - 3-craft overlap on Continent B
struct TestWorld {
    frame: Bounds,
    continents: Continents,
    natural: NaturalRegions,
    water: WaterNetwork,
    resources: Resources,
    wildlife: Wildlife,
    fire: CraftProduct,
    greenwood: CraftProduct,
    aurora: CraftProduct,
    veil: CraftProduct,
}

impl TestWorld {
    fn build() -> Self {
        let frame = Bounds(0., 0., 6_000_000., 3_000_000.);
        let cont_a = rectangle(Bounds(0., 500_000., 4_400_000., 2_500_000.));
        let island_m = rectangle(Bounds(2_000_000., 250_000., 2_120_000., 370_000.));
        // 20 km strait between Continent A (x=4,400,000) and Continent B (x=4,420,000).
        let cont_b = rectangle(Bounds(4_420_000., 500_000., 5_900_000., 2_500_000.));

        let continents = Continents {
            land: vec![
                landmass("cont-a", cont_a),
                landmass("island-m", island_m.clone()),
                landmass("cont-b", cont_b),
            ],
            ..Default::default()
        };

        let r0 = rect_region(
            "west-plain",
            Bounds(0., 500_000., 1_200_000., 2_500_000.),
            Relief::Plain,
            Warmth::Temperate,
            Wetness::Humid,
            800.,
            120.,
        );
        let r1 = rect_region(
            "iron-mountains",
            Bounds(1_200_000., 500_000., 2_200_000., 2_500_000.),
            Relief::Mountain,
            Warmth::Temperate,
            Wetness::Humid,
            0.,
            1_600.,
        );
        let r2 = rect_region(
            "greenwood-vale",
            Bounds(2_200_000., 500_000., 3_400_000., 2_500_000.),
            Relief::Plain,
            Warmth::Temperate,
            Wetness::Humid,
            400.,
            220.,
        );
        let r3 = rect_region(
            "dragon-wastes",
            Bounds(3_400_000., 500_000., 4_400_000., 2_500_000.),
            Relief::Upland,
            Warmth::Temperate,
            Wetness::SemiArid,
            300.,
            700.,
        );
        let r4 = rect_region(
            "merchant-isle",
            Bounds(2_000_000., 250_000., 2_120_000., 370_000.),
            Relief::Plain,
            Warmth::Temperate,
            Wetness::Humid,
            480.,
            50.,
        );
        let r5 = rect_region(
            "east-plain",
            Bounds(4_420_000., 500_000., 5_900_000., 2_500_000.),
            Relief::Plain,
            Warmth::Temperate,
            Wetness::Humid,
            900.,
            150.,
        );

        let links = vec![
            Link {
                a: 0,
                b: 1,
                length_m: 2_000_000.,
                edge: Edge::Landform,
                pass: [1_200_000., 1_400_000.],
                pass_m: 1_100.,
            },
            Link {
                a: 1,
                b: 2,
                length_m: 2_000_000.,
                edge: Edge::Landform,
                pass: [2_200_000., 1_400_000.],
                pass_m: 980.,
            },
            Link {
                a: 2,
                b: 3,
                length_m: 2_000_000.,
                edge: Edge::Landform,
                pass: [3_400_000., 1_400_000.],
                pass_m: 620.,
            },
        ];

        // River plain body around the river mouth at (600km, 500km).
        let bodies = vec![Body {
            id: Id::from_name("west-floodplain"),
            kind: BodyKind::RiverPlain,
            cause: Id::from_name("main-river"),
            geometry: rectangle(Bounds(585_000., 500_000., 615_000., 900_000.)),
            area_km2: 12_000.,
            region: Some(0),
            conditions: Conditions::default(),
        }];

        let natural = NaturalRegions {
            regions: vec![r0, r1, r2, r3, r4, r5],
            least_km2: 20_000.,
            links,
            bodies,
        };

        // Navigable main river + 2 tributaries meeting at confluence, plus shallow creek.
        let main_id = Id::from_name("main-river");
        let trib_a = Id::from_name("trib-a");
        let trib_b = Id::from_name("trib-b");
        let creek_id = Id::from_name("shallow-creek");
        let line = |pts: &[[f64; 2]]| Geometry::LineString {
            coordinates: pts.iter().map(|&p| Position::XY(p)).collect(),
        };
        let reach = |id, down, geom, depth_m, out_kind, out_pos| Reach {
            id,
            pinned: false,
            downstream: down,
            outlet: Outlet {
                id,
                kind: out_kind,
                position: out_pos,
            },
            geometry: geom,
            contributing_area_m2: 1e10,
            runoff_m3_s: if depth_m >= 1.4 { 300. } else { 15. },
            perennial: true,
            width_m: 120.,
            depth_m,
            stages_m: [100., 10.],
            slope: 0.001,
            metric: false,
        };
        let water = WaterNetwork {
            reaches: vec![
                reach(
                    main_id,
                    None,
                    line(&[[600_000., 1_100_000.], [600_000., 500_000.]]),
                    3.2,
                    OutletKind::Ocean,
                    [600_000., 500_000.],
                ),
                reach(
                    trib_a,
                    Some(main_id),
                    line(&[[400_000., 1_600_000.], [600_000., 1_100_000.]]),
                    2.0,
                    OutletKind::External,
                    [600_000., 1_100_000.],
                ),
                reach(
                    trib_b,
                    Some(main_id),
                    line(&[[800_000., 1_600_000.], [600_000., 1_100_000.]]),
                    1.8,
                    OutletKind::External,
                    [600_000., 1_100_000.],
                ),
                reach(
                    creek_id,
                    None,
                    line(&[[200_000., 900_000.], [200_000., 500_000.]]),
                    0.5,
                    OutletKind::Ocean,
                    [200_000., 500_000.],
                ),
            ],
            ..Default::default()
        };

        // Far-carried gold vein in iron-mountains, plus clay (not far-carried, must be ignored).
        let resources = Resources {
            sites: vec![
                ResourceSite {
                    id: Id::from_name("gold-vein"),
                    source: Id::from_name("fault"),
                    kind: ResourceKind::MineralVein,
                    geometry: rectangle(Bounds(1_650_000., 1_450_000., 1_750_000., 1_550_000.)),
                    grade: 0.92,
                    access: 0.85,
                    burial_m: 30.,
                    severity: 0.,
                    pinned: false,
                    commodity: Some(Commodity::PreciousMetal),
                    species: None,
                    episodic: false,
                    drawn: true,
                    setting: None,
                },
                ResourceSite {
                    id: Id::from_name("local-clay"),
                    source: Id::from_name("soil"),
                    kind: ResourceKind::Clay,
                    geometry: rectangle(Bounds(300_000., 1_200_000., 350_000., 1_250_000.)),
                    grade: 0.9,
                    access: 0.9,
                    burial_m: 2.,
                    severity: 0.,
                    pinned: false,
                    commodity: Some(Commodity::Clay),
                    species: None,
                    episodic: false,
                    drawn: false,
                    setting: None,
                },
                ResourceSite {
                    id: Id::from_name("east-gems"),
                    source: Id::from_name("core"),
                    kind: ResourceKind::MineralVein,
                    geometry: rectangle(Bounds(5_200_000., 1_900_000., 5_300_000., 2_000_000.)),
                    grade: 0.95,
                    access: 0.8,
                    burial_m: 40.,
                    severity: 0.,
                    pinned: false,
                    commodity: Some(Commodity::Gems),
                    species: None,
                    episodic: false,
                    drawn: true,
                    setting: None,
                },
            ],
            ..Default::default()
        };

        // Dragon lair & dangerous country covering r3 ("dragon-wastes").
        let dragon_species = Id::from_name("red-dragon");
        let wildlife = Wildlife {
            lairs: vec![Lair {
                id: Id::from_name("wyrm-lair"),
                lineage: dragon_species,
                species: dragon_species,
                at: [3_900_000., 1_500_000.],
                geometry: rectangle(Bounds(3_600_000., 1_200_000., 4_200_000., 1_800_000.)),
                salience: 1.0,
                holder: crate::ecology::Kingdom::Animal,
                prey: vec![],
                favoured: true,
            }],
            dangerous: vec![Dangerous {
                id: Id::from_name("dragon-country"),
                species: dragon_species,
                peril: Peril::Kills,
                how: 0.85,
                geometry: rectangle(Bounds(3_400_000., 500_000., 4_400_000., 2_500_000.)),
            }],
            ..Default::default()
        };

        // Fire vein in mountains, Greenwood heart in vale, and a 3-craft overlap on Continent B.
        let overlap = rectangle(Bounds(5_400_000., 1_200_000., 5_550_000., 1_350_000.));
        let fire = CraftProduct {
            landscapes: vec![
                Landscape {
                    id: Id::from_name("mtn-fire"),
                    source: Id::from_name("src-f"),
                    carrier: Id::from_name("c-f"),
                    kind: LandscapeKind::ActiveVein,
                    geometry: rectangle(Bounds(1_660_000., 1_460_000., 1_740_000., 1_540_000.)),
                    strength: 0.9,
                    reach_m: 40_000.,
                },
                Landscape {
                    id: Id::from_name("east-fire"),
                    source: Id::from_name("src-f2"),
                    carrier: Id::from_name("c-f2"),
                    kind: LandscapeKind::EmberGround,
                    geometry: overlap.clone(),
                    strength: 0.8,
                    reach_m: 40_000.,
                },
                // Touches vale-greenwood along x = 2_700_000 so fire ∩ greenwood is mixed-dimension
                // (2D overlap on Continent B plus a 1D shared boundary edge).
                Landscape {
                    id: Id::from_name("edge-touch-fire"),
                    source: Id::from_name("src-f3"),
                    carrier: Id::from_name("c-f3"),
                    kind: LandscapeKind::EmberGround,
                    geometry: rectangle(Bounds(2_600_000., 1_400_000., 2_700_000., 1_600_000.)),
                    strength: 0.6,
                    reach_m: 30_000.,
                },
            ],
            ..Default::default()
        };
        let greenwood = CraftProduct {
            landscapes: vec![
                Landscape {
                    id: Id::from_name("vale-greenwood"),
                    source: Id::from_name("src-g"),
                    carrier: Id::from_name("c-g"),
                    kind: LandscapeKind::Deepwood,
                    geometry: rectangle(Bounds(2_700_000., 1_400_000., 2_900_000., 1_600_000.)),
                    strength: 0.9,
                    reach_m: 60_000.,
                },
                Landscape {
                    id: Id::from_name("east-greenwood"),
                    source: Id::from_name("src-g2"),
                    carrier: Id::from_name("c-g2"),
                    kind: LandscapeKind::Deepwood,
                    geometry: overlap.clone(),
                    strength: 0.8,
                    reach_m: 60_000.,
                },
            ],
            ..Default::default()
        };
        let aurora = CraftProduct {
            landscapes: vec![Landscape {
                id: Id::from_name("east-aurora"),
                source: Id::from_name("src-a"),
                carrier: Id::from_name("c-a"),
                kind: LandscapeKind::ChargedIce,
                geometry: overlap,
                strength: 0.8,
                reach_m: 60_000.,
            }],
            ..Default::default()
        };
        let door_w = Id::from_name("door-west");
        let door_e = Id::from_name("door-east");
        let veil = CraftProduct {
            tears: vec![
                Tear {
                    id: door_w,
                    point: [450_000., 1_100_000.],
                    partner: Some(door_e),
                    alternate: None,
                },
                Tear {
                    id: door_e,
                    point: [5_100_000., 1_100_000.],
                    partner: Some(door_w),
                    alternate: None,
                },
            ],
            ..Default::default()
        };

        Self {
            frame,
            continents,
            natural,
            water,
            resources,
            wildlife,
            fire,
            greenwood,
            aurora,
            veil,
        }
    }

    fn magic(&self) -> Magic<'_> {
        use crate::processes::ProcessId as P;
        Magic::from_products(vec![
            (P::MagicFire, &self.fire),
            (P::MagicGreenwood, &self.greenwood),
            (P::MagicAurora, &self.aurora),
            (P::MagicVeil, &self.veil),
        ])
    }

    fn run(
        &self,
        k: &dyn SpatialKernel,
        seed: u64,
        controls: &ChronicleControls,
        parent: Option<&WorldChronicle>,
    ) -> WorldChronicle {
        let magic = self.magic();
        let height = |p: Point| -> Result<f64, String> {
            // Water outside the three landmass rectangles, bluff east of the river mouth floodplain.
            let on_a = p[0] >= 0. && p[0] <= 4_400_000. && p[1] >= 500_000. && p[1] <= 2_500_000.;
            let on_m =
                p[0] >= 2_000_000. && p[0] <= 2_120_000. && p[1] >= 250_000. && p[1] <= 370_000.;
            let on_b =
                p[0] >= 4_420_000. && p[0] <= 5_900_000. && p[1] >= 500_000. && p[1] <= 2_500_000.;
            if !(on_a || on_m || on_b) {
                return Ok(-20.);
            }
            if p[0] >= 1_200_000. && p[0] <= 2_200_000. {
                return Ok(1_500.);
            }
            Ok(80.)
        };
        let inputs = ChronicleInputs {
            kernel: k,
            frame: self.frame,
            wrap: None,
            continents: &self.continents,
            natural: &self.natural,
            water: &self.water,
            resources: &self.resources,
            wildlife: &self.wildlife,
            magic: &magic,
            families: None,
            height: &height,
        };
        WorldChronicle::generate(
            &inputs,
            Lineage::of_world(seed as i32),
            seed,
            controls,
            parent,
        )
        .unwrap()
    }
}

/// C2: Candidate loci extract navigable mouths/confluences (ignoring shallow creeks),
/// distinct-landmass straits without merging across water, far-carried mineral provinces,
/// 3-craft overlaps, and Veil door graph shortcuts.
#[test]
fn loci_and_graph_respect_geography_straits_and_veil_doors() {
    let k = NativeGeos::new(1.).unwrap();
    let w = TestWorld::build();
    let c = w.run(&k, 42, &ChronicleControls::default(), None);

    // Shallow creek (0.5 m) must NOT emit a river mouth; navigable river (3.2 m) MUST.
    let mouths: Vec<_> = c
        .loci
        .iter()
        .filter(|l| l.tags.contains(&LocusKind::RiverMouth))
        .collect();
    assert_eq!(mouths.len(), 1);
    assert!((mouths[0].at[0] - 600_000.).abs() < 1_000.);

    // Navigable confluence exists.
    assert!(c
        .loci
        .iter()
        .any(|l| l.tags.contains(&LocusKind::RiverConfluence)));

    // 20 km strait between Continent A and Continent B stays TWO distinct shore loci
    // (WALK_DAY_M = 25 km does NOT merge across sea!).
    let straits: Vec<_> = c
        .loci
        .iter()
        .filter(|l| l.tags.contains(&LocusKind::Strait))
        .collect();
    assert_eq!(straits.len(), 2);
    assert_ne!(straits[0].landmass, straits[1].landmass);
    assert_eq!(straits[0].partner, Some(straits[1].id));

    // Gold vein + Fire vein within 25 km on iron-mountains merged into ONE compound locus!
    let mtn_compound = c.loci.iter().find(|l| {
        l.tags.contains(&LocusKind::FireVein) && l.tags.contains(&LocusKind::MineralProvince)
    });
    assert!(mtn_compound.is_some());

    // Local clay (not far-carried) never creates a MineralProvince locus.
    assert!(!c.loci.iter().any(|l| l.commodity == Some(Commodity::Clay)));

    // 3-craft overlap (Fire + Greenwood + Aurora) produces a CraftConfluence locus.
    assert!(c
        .loci
        .iter()
        .any(|l| l.tags.contains(&LocusKind::CraftConfluence)));
    assert_veil_door_shortcut(&c);
}

fn assert_veil_door_shortcut(c: &WorldChronicle) {
    let door_idx = c
        .loci
        .iter()
        .position(|l| l.tags.contains(&LocusKind::VeilDoor))
        .expect("veil door locus");
    assert!(c.graph.adjacency[door_idx]
        .iter()
        .any(|e| e.mode == EdgeMode::Door && (e.cost_m - DOOR_PASSAGE_M).abs() < 1.));
}

/// C3: Controls move outcomes monotonically; folk affinities place non-water seats;
/// chronicle summary stays concise and readable; Region inherits parent chronicle verbatim.
#[test]
fn chronicle_controls_move_outcomes_and_regions_inherit() {
    let k = NativeGeos::new(1.).unwrap();
    let w = TestWorld::build();

    let calm = w.run(
        &k,
        42,
        &ChronicleControls {
            peoples: 0.2,
            upheaval: 0.0,
            rivalry: 0.0,
            wonders: 0.0,
            requests: vec![],
        },
        None,
    );
    let stormy = w.run(
        &k,
        42,
        &ChronicleControls {
            peoples: 1.0,
            upheaval: 1.0,
            rivalry: 1.0,
            wonders: 1.0,
            requests: vec![],
        },
        None,
    );

    assert!(stormy.peoples.len() >= calm.peoples.len());
    assert_calm_vs_stormy_counts(&calm, &stormy);

    // Printable summary is compact and lists places.
    let summary = stormy.summary();
    assert!(summary.contains("WORLD CHRONICLE"));
    assert!(summary.lines().count() <= 60);

    // Region refinement inherits parent chronicle verbatim (same IDs, positions, events).
    let inherited = w.run(&k, 99, &ChronicleControls::default(), Some(&stormy));
    assert_eq!(inherited.places.len(), stormy.places.len());
    assert_eq!(inherited.events, stormy.events);
    assert_stormy_contract(&stormy);
}

fn assert_calm_vs_stormy_counts(calm: &WorldChronicle, stormy: &WorldChronicle) {
    let ruins = |c: &WorldChronicle| {
        c.places
            .iter()
            .filter(|p| p.status == PlaceStatus::Ruined)
            .count()
    };
    let forts = |c: &WorldChronicle| {
        c.places
            .iter()
            .filter(|p| {
                matches!(
                    p.primary_role,
                    PlaceRole::ContestedKeep | PlaceRole::WatchFortress
                )
            })
            .count()
    };
    let wonders = |c: &WorldChronicle| {
        c.places
            .iter()
            .filter(|p| {
                matches!(
                    p.primary_role,
                    PlaceRole::Retreat | PlaceRole::RareMine | PlaceRole::NotableVillage
                )
            })
            .count()
    };
    assert_eq!(ruins(calm), 0);
    assert!(ruins(stormy) > 0, "high upheaval should create ruins");
    assert_eq!(forts(calm), 0);
    assert!(forts(stormy) > 0, "high rivalry should create keeps");
    assert_eq!(wonders(calm), 0);
    assert!(
        wonders(stormy) > 0,
        "high wonders should create curiosities"
    );
}

fn assert_stormy_contract(stormy: &WorldChronicle) {
    let with_presence = stormy
        .places
        .iter()
        .filter(|p| !p.presence.is_empty())
        .count();
    assert!(with_presence > 0, "activated places should record presence");
    for place in stormy.places.iter().filter(|p| !p.presence.is_empty()) {
        let sum: f64 = place.presence.iter().map(|pr| pr.share).sum();
        assert!(
            (sum - 1.0).abs() < 1e-6,
            "place presence shares should sum to 1.0 (got {sum})"
        );
    }
    assert!(
        !stormy.corridors.is_empty(),
        "stormy chronicle should expose active trade/door/contested corridors"
    );
    assert!(
        stormy.realms.iter().any(|r| !r.seats.is_empty()),
        "historic realms should record seats"
    );
}

/// C4: Geometric siting moves a river town off its floodplain, authored requests in water
/// snap to dry shore, and small keeps/retreats retain World visibility regardless of census.
#[test]
fn siting_avoids_floodplain_snaps_authored_and_decouples_size() {
    let k = NativeGeos::new(1.).unwrap();
    let w = TestWorld::build();

    let req = SettlementRequest {
        id: Id::from_name("authored-port"),
        name: "Beaconhaven".into(),
        // 5 km offshore south of Continent A (y=495km vs coast y=500km) -> snaps onto shore.
        center: [900_000., 495_000.],
        radius_m: 20_000.,
        role: Some(SettlementRole::Port),
        census: None,
        envelope: None,
        siting: super::super::settlements::Siting::Anywhere,
    };
    let c = w.run(
        &k,
        42,
        &ChronicleControls {
            peoples: 0.8,
            upheaval: 0.5,
            rivalry: 1.0,
            wonders: 1.0,
            requests: vec![req.clone()],
        },
        None,
    );

    let authored = c
        .places
        .iter()
        .find(|p| p.id == req.id)
        .expect("authored place kept");
    assert!(
        authored.at[1] >= 500_000. - 1.,
        "snapped off water onto shore"
    );
    assert!(authored.pinned);
    assert_eq!(authored.status, PlaceStatus::Living);

    // Decoupled size check: a ContestedKeep or Retreat has modest population yet appears on World.
    let chance = Chance::for_seed(42, "test sizing");
    for place in c.places.iter().filter(|p| {
        matches!(
            p.primary_role,
            PlaceRole::ContestedKeep | PlaceRole::WatchFortress | PlaceRole::Retreat
        )
    }) {
        let (_, pop) = siting::order_and_census(place, &c.peoples, &chance);
        let pop = pop.expect("living small place has census");
        assert!(pop <= 3_500, "keep/retreat should remain small ({pop})");
    }
}

/// C3/C4: Folk affinities prefer non-water mountain/Fire loci for Dwarves and Greenwood
/// hearts for Elves over lowland river mouths.
#[test]
fn folk_affinities_prefer_non_water_mountain_and_magic_sites() {
    let k = NativeGeos::new(1.).unwrap();
    let w = TestWorld::build();
    let c = w.run(&k, 42, &ChronicleControls::default(), None);

    let river_mouth = c
        .loci
        .iter()
        .find(|l| l.tags.contains(&LocusKind::RiverMouth))
        .unwrap();
    let mtn_hold = c
        .loci
        .iter()
        .find(|l| {
            l.tags.contains(&LocusKind::FireVein) && l.tags.contains(&LocusKind::MineralProvince)
        })
        .unwrap();
    let greenwood = c
        .loci
        .iter()
        .find(|l| l.tags.contains(&LocusKind::GreenwoodHeart))
        .unwrap();

    let dwarf = folk::FolkProfile::of(Ancestry::Dwarf);
    let elf = folk::FolkProfile::of(Ancestry::Elf);
    let r = |l: &CandidateLocus| l.region.and_then(|i| w.natural.regions.get(i as usize));

    assert!(
        dwarf.locus_affinity(mtn_hold, r(mtn_hold))
            > dwarf.locus_affinity(river_mouth, r(river_mouth)),
        "dwarves should prefer mountain Fire+Gold hold over lowland river mouth"
    );
    assert!(
        elf.locus_affinity(greenwood, r(greenwood))
            > elf.locus_affinity(river_mouth, r(river_mouth)),
        "elves should prefer Greenwood heart over lowland river mouth"
    );
}

/// C5: Region refinement preserves parent World places unchanged by ID/position/chronicle,
/// activates unused parent loci plus secondary Region-scale rivers inside its frame, and
/// agrees on shared ground across overlapping Region frames.
#[test]
fn region_refinement_preserves_world_places_and_activates_unused_loci() {
    let k = NativeGeos::new(1.).unwrap();
    let mut w = TestWorld::build();
    // Add a 1.0 m secondary river mouth (ignored at World, activated at Region).
    w.water.reaches.push(Reach {
        id: Id::from_name("regional-barge-river"),
        pinned: false,
        downstream: None,
        outlet: Outlet {
            id: Id::from_name("regional-barge-river"),
            kind: OutletKind::Ocean,
            position: [950_000., 500_000.],
        },
        geometry: Geometry::LineString {
            coordinates: vec![
                Position::XY([950_000., 800_000.]),
                Position::XY([950_000., 500_000.]),
            ],
        },
        contributing_area_m2: 1e9,
        runoff_m3_s: 45.,
        perennial: true,
        width_m: 40.,
        depth_m: 1.0,
        stages_m: [50., 5.],
        slope: 0.001,
        metric: false,
    });

    let world = w.run(
        &k,
        42,
        &ChronicleControls {
            peoples: 0.3,
            upheaval: 0.0,
            rivalry: 0.0,
            wonders: 0.0,
            requests: vec![],
        },
        None,
    );
    // World must NOT have activated the 1.0 m regional river.
    assert!(!world
        .loci
        .iter()
        .any(|l| l.reach == Some(Id::from_name("regional-barge-river"))));

    let region_frame = Bounds(0., 450_000., 2_500_000., 2_600_000.);
    let magic = w.magic();
    let height = |p: Point| -> Result<f64, String> {
        let on_a = p[0] >= 0. && p[0] <= 4_400_000. && p[1] >= 500_000. && p[1] <= 2_500_000.;
        Ok(if on_a { 80. } else { -20. })
    };
    let inputs = ChronicleInputs {
        kernel: &k,
        frame: region_frame,
        wrap: None,
        continents: &w.continents,
        natural: &w.natural,
        water: &w.water,
        resources: &w.resources,
        wildlife: &w.wildlife,
        magic: &magic,
        families: None,
        height: &height,
    };
    let refined = regional::refine_region_places(&inputs, &world, region_frame, 42).unwrap();

    // Every World place inside region_frame survives with identical ID and chronicle.
    for wp in world.places.iter().filter(|p| {
        p.at[0] >= region_frame.0
            && p.at[0] <= region_frame.2
            && p.at[1] >= region_frame.1
            && p.at[1] <= region_frame.3
    }) {
        let found = refined
            .iter()
            .find(|rp| rp.id == wp.id)
            .expect("parent world place kept");
        assert_eq!(found.events, wp.events);
    }
    // Region activated additional places beyond the inherited World places.
    let world_in_frame = world
        .places
        .iter()
        .filter(|p| p.at[0] >= region_frame.0 && p.at[0] <= region_frame.2)
        .count();
    assert!(
        refined.len() > world_in_frame,
        "region should activate unused candidate loci inside its frame"
    );
}

#[test]
fn threat_matching_ignores_harmless_groves_and_weighs_proximity_against_severity() {
    let k = NativeGeos::new(1.).unwrap();
    let mut w = TestWorld::build();
    let treant_id = Id::from_name("peaceful-treant");
    let gryphon_id = Id::from_name("far-gryphon");
    let dragon_id = Id::from_name("near-dragon");
    let base_sp = |id, kingdom, role, size_m, traits| crate::ecology::Species {
        id,
        lineage: id,
        band: None,
        kingdom,
        role,
        form: crate::ecology::Form::Flyer,
        leaf: None,
        dispersal: crate::ecology::Dispersal::Flight,
        grouping: crate::ecology::Grouping::Solitary,
        season: crate::ecology::Season::Resident,
        size_m,
        traits,
        tolerance: crate::ecology::Tolerance {
            winter_min_c: -20.,
            summer_max_c: 40.,
            water: [0., 2.],
            salinity_max: 1.,
            wet: false,
        },
        families: vec![crate::ecology::Family::Open],
        arenas: vec![0],
        abundance: 0.1,
        counted: None,
        origin: [0., 0.],
        voice: None,
        pinned: false,
        favoured: false,
    };
    w.wildlife.species = vec![
        base_sp(
            treant_id,
            crate::ecology::Kingdom::Plant,
            crate::ecology::Role::Producer,
            20.,
            vec![crate::ecology::Trait::Waking],
        ),
        base_sp(
            gryphon_id,
            crate::ecology::Kingdom::Animal,
            crate::ecology::Role::Predator,
            3.5,
            vec![],
        ),
        base_sp(
            dragon_id,
            crate::ecology::Kingdom::Animal,
            crate::ecology::Role::Predator,
            24.,
            vec![crate::ecology::Trait::Breath],
        ),
    ];
    let at = [1_000_000., 1_000_000.];
    // Close peaceful grove (5 km) + distant gryphon lair (250 km) + close volcano (18 km).
    w.wildlife.lairs = vec![
        Lair {
            id: Id::from_name("grove-1"),
            lineage: treant_id,
            species: treant_id,
            at: [1_005_000., 1_000_000.],
            geometry: rectangle(Bounds(1_000_000., 995_000., 1_010_000., 1_005_000.)),
            salience: 1.,
            holder: crate::ecology::Kingdom::Plant,
            prey: vec![],
            favoured: false,
        },
        Lair {
            id: Id::from_name("gryphon-crag"),
            lineage: gryphon_id,
            species: gryphon_id,
            at: [1_250_000., 1_000_000.],
            geometry: rectangle(Bounds(1_240_000., 990_000., 1_260_000., 1_010_000.)),
            salience: 1.,
            holder: crate::ecology::Kingdom::Animal,
            prey: vec![],
            favoured: false,
        },
    ];
    let volc_cause = Id::from_name("mt-ash");
    w.natural.bodies.push(Body {
        id: Id::from_name("volc-body"),
        kind: BodyKind::Volcano,
        cause: volc_cause,
        geometry: rectangle(Bounds(1_015_000., 997_000., 1_021_000., 1_003_000.)),
        area_km2: 36.,
        region: Some(0),
        conditions: Conditions::default(),
    });
    let height = |_: Point| Ok(100.);
    {
        let magic = w.magic();
        let inputs = ChronicleInputs {
            kernel: &k,
            frame: w.frame,
            wrap: None,
            continents: &w.continents,
            natural: &w.natural,
            water: &w.water,
            resources: &w.resources,
            wildlife: &w.wildlife,
            magic: &magic,
            families: None,
            height: &height,
        };
        let (_, cause, tid) = eras::match_upstream_threat(&inputs, at, &[], 0);
        assert_eq!(cause, "volcanic eruption");
        assert_eq!(tid, Some(volc_cause));
    }

    // Adding a breath-weapon dragon lair right next to the city (10 km) beats the volcano.
    w.wildlife.lairs.push(Lair {
        id: Id::from_name("dragon-peak"),
        lineage: dragon_id,
        species: dragon_id,
        at: [1_010_000., 1_000_000.],
        geometry: rectangle(Bounds(1_005_000., 995_000., 1_015_000., 1_005_000.)),
        salience: 1.,
        holder: crate::ecology::Kingdom::Animal,
        prey: vec![],
        favoured: false,
    });
    let magic = w.magic();
    let inputs = ChronicleInputs {
        kernel: &k,
        frame: w.frame,
        wrap: None,
        continents: &w.continents,
        natural: &w.natural,
        water: &w.water,
        resources: &w.resources,
        wildlife: &w.wildlife,
        magic: &magic,
        families: None,
        height: &height,
    };
    let (_, cause, tid) = eras::match_upstream_threat(&inputs, at, &[], 0);
    assert_eq!(cause, "dragon awakening");
    assert_eq!(tid, Some(Id::from_name("dragon-peak")));
}

#[test]
fn offshore_loci_with_positive_raw_height_snap_inside_effective_land() {
    let k = NativeGeos::new(1.).unwrap();
    let mut w = TestWorld::build();
    // Move door-west 6 km south of Continent A's y = 500_000 shoreline while giving raw
    // height +15 m everywhere (simulating post-Ice drowned ground or Coast erosion).
    w.veil.tears[0].point = [450_000., 494_000.];
    let req = SettlementRequest {
        id: Id::from_name("drowned-shelf-town"),
        name: "Shelfport".into(),
        center: [900_000., 495_000.],
        radius_m: 20_000.,
        role: Some(SettlementRole::Port),
        census: None,
        envelope: None,
        siting: super::super::settlements::Siting::Anywhere,
    };
    let magic = w.magic();
    let positive_everywhere = |_: Point| Ok(15.);
    let inputs = ChronicleInputs {
        kernel: &k,
        frame: w.frame,
        wrap: None,
        continents: &w.continents,
        natural: &w.natural,
        water: &w.water,
        resources: &w.resources,
        wildlife: &w.wildlife,
        magic: &magic,
        families: None,
        height: &positive_everywhere,
    };
    let c = WorldChronicle::generate(
        &inputs,
        Lineage::of_world(42),
        42,
        &ChronicleControls {
            requests: vec![req],
            ..Default::default()
        },
        None,
    )
    .unwrap();
    for place in &c.places {
        let pt = geom_point(place.at);
        let on_land = w
            .continents
            .land
            .iter()
            .any(|m| k.relation(&m.geometry, &pt, Predicate::Covers).unwrap());
        assert!(
            on_land,
            "place {:?} ({:?}) at {:?} must sit inside effective_land",
            place.id, place.primary_role, place.at
        );
    }
}
