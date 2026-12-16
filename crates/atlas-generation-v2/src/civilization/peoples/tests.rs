//! Unit tests for K4 & K5: off-lattice `Cultures` on `forming` + `WorldChronicle`.
use super::*;
use crate::{
    civilization::{
        catalogues::folk::FolkOrigin,
        chronicle::{
            ActivatedPlace, ChronicleEvent, Era, EventKind, HistoricPeople, PlaceRole, PlaceStatus,
            WorldChronicle,
        },
    },
    continents::{LandOrigin, Landmass},
    crafts::Magic,
    ecology::{
        Atmosphere, Character, Conditions, Dangerous, NaturalRegion, Peril, Relief, SupportKind,
        Warmth, Wetness, Wildlife,
    },
    hydrology::WaterNetwork,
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
    crafts: Vec<(SupportKind, f64)>,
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
            low_m: height_m - 50.,
            high_m: height_m + 150.,
            slope: if relief == Relief::Mountain {
                0.16
            } else {
                0.02
            },
            valley: [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)],
            coast_km,
            floodplain: if relief == Relief::Plain { 0.1 } else { 0.0 },
            crafts,
            ..Default::default()
        },
    }
}

fn landmass(name: &str, b: Bounds) -> Arc<Landmass> {
    Arc::new(Landmass {
        id: Id::from_name(name),
        origin: LandOrigin::default(),
        geometry: rectangle(b),
        pinned: false,
        reaches: Vec::new(),
    })
}

fn simple_people(
    id: &str,
    ancestry: Ancestry,
    region: u32,
    openness: f64,
    gov: Governance,
) -> HistoricPeople {
    HistoricPeople {
        id: Id::from_name(id),
        ancestry,
        homeland_region: region,
        seat_locus: None,
        substrate_language: None,
        relict_refuge: None,
        openness,
        urbanism: 0.5,
        governance: gov,
    }
}

fn simple_place(
    id: &str,
    at: Point,
    role: PlaceRole,
    primary_people: Option<Id>,
    peoples: Vec<Id>,
    events: Vec<ChronicleEvent>,
) -> ActivatedPlace {
    ActivatedPlace {
        id: Id::from_name(id),
        locus_id: Id::from_name(&format!("locus-{id}")),
        at,
        primary_role: role,
        roles: vec![role],
        status: PlaceStatus::Living,
        founded_era: Era::ContactAndEmpires,
        primary_people,
        peoples,
        presence: vec![],
        substrate_language: None,
        realm: None,
        rivals: vec![],
        pinned: false,
        name: None,
        requested_census: None,
        requested_envelope: None,
        site_qualities: vec![],
        causes: vec![],
        events,
        centrality: 3,
    }
}

#[test]
fn unpeopled_ground_stays_empty_and_lands_do_not_overlap() {
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 4_000_000., 1_200_000.);
    let continents = Continents {
        land: vec![landmass("cont", Bounds(0., 0., 4_000_000., 1_200_000.))],
        ..Default::default()
    };
    let natural = NaturalRegions {
        regions: vec![
            rect_region(
                "west-plain",
                Bounds(0., 0., 1_000_000., 1_200_000.),
                Relief::Plain,
                Warmth::Temperate,
                Wetness::Humid,
                400.,
                120.,
                vec![],
            ),
            rect_region(
                "mid-danger",
                Bounds(1_000_000., 0., 2_000_000., 1_200_000.),
                Relief::Plain,
                Warmth::Temperate,
                Wetness::Humid,
                0.,
                150.,
                vec![],
            ),
            rect_region(
                "east-ice",
                Bounds(2_000_000., 0., 4_000_000., 1_200_000.),
                Relief::Ice,
                Warmth::Polar,
                Wetness::Humid,
                400.,
                900.,
                vec![],
            ),
        ],
        ..Default::default()
    };
    let wildlife = Wildlife {
        dangerous: vec![Dangerous {
            id: Id::from_name("dragon-badlands"),
            species: Id::from_name("wyrm"),
            peril: Peril::Kills,
            how: 0.85,
            geometry: rectangle(Bounds(1_000_000., 0., 2_000_000., 1_200_000.)),
        }],
        ..Default::default()
    };
    let water = WaterNetwork::default();
    let magic = Magic::from_products(vec![]);
    let chron = WorldChronicle {
        peoples: vec![simple_people(
            "west-folk",
            Ancestry::Human,
            0,
            0.5,
            Governance::Kingship,
        )],
        ..Default::default()
    };
    let inputs = CultureInputs {
        kernel: &k,
        frame,
        wrap: None,
        terrain: None,
        continents: &continents,
        natural: &natural,
        biomes: None,
        cover: None,
        wildlife: Some(&wildlife),
        water: &water,
        magic: &magic,
        families: None,
        chronicle: Some(&chron),
        lineage: Lineage::of_world(11),
        seed: 11,
    };
    let cultures = Cultures::generate_formed(&inputs, &CultureControls::default(), None).unwrap();
    let ix = cultures.lookup(&k).unwrap();

    assert!(ix.at([500_000., 600_000.]).unwrap().is_some());
    assert!(
        ix.at([1_500_000., 600_000.]).unwrap().is_none(),
        "dangerous badlands must stay unpeopled"
    );
    assert!(
        ix.at([3_000_000., 600_000.]).unwrap().is_none(),
        "polar ice must stay unpeopled"
    );
    for i in 0..cultures.lands.len() {
        for j in (i + 1)..cultures.lands.len() {
            if let Some(ov) = k
                .overlay(
                    &cultures.lands[i].geometry,
                    &cultures.lands[j].geometry,
                    Overlay::Intersection,
                )
                .unwrap()
                .and_then(polygonal_only)
            {
                assert!(
                    k.area(&ov).unwrap() / 1e6 < 1.0,
                    "majority lands must not overlap"
                );
            }
        }
    }
}

#[test]
fn isolationist_heartland_stays_pure_and_open_frontier_reaches_further() {
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 1_100_000., 800_000.);
    let continents = Continents {
        land: vec![landmass("cont", frame)],
        ..Default::default()
    };
    let natural = NaturalRegions {
        regions: vec![
            rect_region(
                "west-hold",
                Bounds(0., 0., 550_000., 800_000.),
                Relief::Plain,
                Warmth::Temperate,
                Wetness::Humid,
                0.,
                300.,
                vec![],
            ),
            rect_region(
                "east-plain",
                Bounds(550_000., 0., 1_100_000., 800_000.),
                Relief::Plain,
                Warmth::Temperate,
                Wetness::Humid,
                0.,
                180.,
                vec![],
            ),
        ],
        ..Default::default()
    };
    let water = WaterNetwork::default();
    let magic = Magic::from_products(vec![]);
    let iso_id = Id::from_name("iso-dwarves");
    let open_id = Id::from_name("open-humans");
    let chron = WorldChronicle {
        peoples: vec![
            simple_people("iso-dwarves", Ancestry::Dwarf, 0, 0.12, Governance::Clans),
            simple_people(
                "open-humans",
                Ancestry::Human,
                1,
                0.88,
                Governance::Merchants,
            ),
        ],
        ..Default::default()
    };
    let inputs = CultureInputs {
        kernel: &k,
        frame,
        wrap: None,
        terrain: None,
        continents: &continents,
        natural: &natural,
        biomes: None,
        cover: None,
        wildlife: None,
        water: &water,
        magic: &magic,
        families: None,
        chronicle: Some(&chron),
        lineage: Lineage::of_world(23),
        seed: 23,
    };
    let controls = CultureControls {
        contact: 0.9,
        ..Default::default()
    };
    let cultures = Cultures::generate_formed(&inputs, &controls, None).unwrap();
    let feats = cultures.features();
    let ids: BTreeSet<Id> = feats.iter().map(|f| f.id).collect();
    assert_eq!(
        ids.len(),
        feats.len(),
        "every published culture/heartland/range/faith feature must have a unique ID"
    );
    let ix = cultures.lookup(&k).unwrap();

    let hl = cultures
        .heartlands
        .iter()
        .find(|h| h.culture == iso_id)
        .expect("isolationist heartland must form");
    let hl_pt = xy(k.interior_position(&hl.geometry).unwrap());
    let demo = ix
        .demographics_at(hl_pt)
        .unwrap()
        .expect("heartland peopled");
    let own_share = demo
        .cultures
        .iter()
        .find(|(f, _)| f.id == iso_id || f.parent == Some(iso_id))
        .map_or(0., |(_, s)| *s);
    assert!(
        own_share >= HEARTLAND_MIN_SHARE - 1e-6,
        "isolationist heartland own share {own_share:.3} < {HEARTLAND_MIN_SHARE}"
    );

    let area_of = |cid: Id| -> f64 {
        cultures
            .ranges
            .iter()
            .filter(|r| r.culture == cid && r.kind == RangeKind::Frontier)
            .map(|r| k.area(&r.geometry).unwrap_or(0.) / 1e6)
            .sum()
    };
    assert!(
        area_of(open_id) > area_of(iso_id),
        "open frontier ({:.0} km²) should exceed isolationist ({:.0} km²)",
        area_of(open_id),
        area_of(iso_id)
    );
}

#[test]
fn familiar_zero_synthesizes_emergent_folks_and_diversity_scales_rural_homelands() {
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 2_000_000., 1_000_000.);
    let continents = Continents {
        land: vec![landmass("cont", frame)],
        ..Default::default()
    };
    let mut regions = vec![];
    for gx in 0..4 {
        for gy in 0..2 {
            let b = Bounds(
                gx as f64 * 500_000.,
                gy as f64 * 500_000.,
                (gx + 1) as f64 * 500_000.,
                (gy + 1) as f64 * 500_000.,
            );
            regions.push(rect_region(
                &format!("reg-{gx}-{gy}"),
                b,
                Relief::Plain,
                Warmth::Temperate,
                Wetness::Humid,
                0.,
                200.,
                vec![],
            ));
        }
    }
    let natural = NaturalRegions {
        regions,
        ..Default::default()
    };
    let water = WaterNetwork::default();
    let magic = Magic::from_products(vec![]);
    let inputs = CultureInputs {
        kernel: &k,
        frame,
        wrap: None,
        terrain: None,
        continents: &continents,
        natural: &natural,
        biomes: None,
        cover: None,
        wildlife: None,
        water: &water,
        magic: &magic,
        families: None,
        chronicle: None,
        lineage: Lineage::of_world(31),
        seed: 31,
    };
    let emergent = Cultures::generate_formed(
        &inputs,
        &CultureControls {
            familiar: 0.0,
            diversity: 0.8,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(
        emergent.folk.iter().any(|f| {
            f.folk_kind
                .as_ref()
                .is_some_and(|fk| matches!(fk.origin, FolkOrigin::Emergent { .. }))
        }),
        "familiar = 0.0 must synthesize emergent FolkKinds"
    );

    let low_div = Cultures::generate_formed(
        &inputs,
        &CultureControls {
            diversity: 0.1,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let high_div = Cultures::generate_formed(
        &inputs,
        &CultureControls {
            diversity: 0.95,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(
        high_div.lands.len() > low_div.lands.len(),
        "higher diversity ({}) should raise rural homeland count ({})",
        high_div.lands.len(),
        low_div.lands.len()
    );
}

#[test]
fn three_culture_sea_port_crystallizes_blend_and_common_tongue() {
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 1_800_000., 1_200_000.);
    let continents = Continents {
        land: vec![landmass("cont", frame)],
        ..Default::default()
    };
    let natural = NaturalRegions {
        regions: vec![
            rect_region(
                "nw",
                Bounds(0., 600_000., 900_000., 1_200_000.),
                Relief::Plain,
                Warmth::Temperate,
                Wetness::Humid,
                300.,
                120.,
                vec![],
            ),
            rect_region(
                "ne",
                Bounds(900_000., 600_000., 1_800_000., 1_200_000.),
                Relief::Plain,
                Warmth::Temperate,
                Wetness::Humid,
                300.,
                120.,
                vec![],
            ),
            rect_region(
                "south",
                Bounds(0., 0., 1_800_000., 600_000.),
                Relief::Plain,
                Warmth::Tropical,
                Wetness::Humid,
                500.,
                100.,
                vec![],
            ),
        ],
        ..Default::default()
    };
    let water = WaterNetwork::default();
    let magic = Magic::from_products(vec![]);
    let p1 = Id::from_name("p1");
    let p2 = Id::from_name("p2");
    let p3 = Id::from_name("p3");
    let hub = [900_000., 600_000.];
    let chron = WorldChronicle {
        peoples: vec![
            simple_people("p1", Ancestry::Human, 0, 0.85, Governance::Merchants),
            simple_people("p2", Ancestry::Elf, 1, 0.80, Governance::Council),
            simple_people("p3", Ancestry::Halfling, 2, 0.85, Governance::Merchants),
        ],
        places: vec![simple_place(
            "grand-entrepot",
            hub,
            PlaceRole::Entrepot,
            Some(p1),
            vec![p1, p2, p3],
            vec![],
        )],
        ..Default::default()
    };
    let inputs = CultureInputs {
        kernel: &k,
        frame,
        wrap: None,
        terrain: None,
        continents: &continents,
        natural: &natural,
        biomes: None,
        cover: None,
        wildlife: None,
        water: &water,
        magic: &magic,
        families: None,
        chronicle: Some(&chron),
        lineage: Lineage::of_world(41),
        seed: 41,
    };
    let cultures = Cultures::generate_formed(
        &inputs,
        &CultureControls {
            contact: 0.8,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(
        !cultures.blends.is_empty(),
        "3-culture entrepot must crystallize a Blended Culture"
    );
    let blend_folk = cultures
        .folk
        .iter()
        .find(|f| !f.blended_from.is_empty())
        .expect("blended folk recorded");
    assert!(blend_folk.blended_from.len() >= 2);
    assert!(
        !cultures.common_tongues.is_empty(),
        "entrepot must emit a Common Tongue"
    );
    let ix = cultures.lookup(&k).unwrap();
    let demo = ix.demographics_at(hub).unwrap().expect("hub peopled");
    assert!(demo.cultures.len() >= 2, "hub must report mixed cultures");
    assert!(
        demo.languages.len() >= 2,
        "hub must report mixed languages + common tongue"
    );
    let csum: f64 = demo.cultures.iter().map(|(_, s)| *s).sum();
    let lsum: f64 = demo.languages.iter().map(|l| l.share).sum();
    assert!((csum - 1.0).abs() < 1e-6);
    assert!((lsum - 1.0).abs() < 1e-6);
}

#[test]
fn spreading_faith_crosses_borders_syncretizes_and_schisms_causally() {
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 1_400_000., 900_000.);
    let continents = Continents {
        land: vec![landmass("cont", frame)],
        ..Default::default()
    };
    let natural = NaturalRegions {
        regions: vec![
            rect_region(
                "grove-west",
                Bounds(0., 0., 700_000., 900_000.),
                Relief::Plain,
                Warmth::Temperate,
                Wetness::Humid,
                0.,
                150.,
                vec![(SupportKind::Greenwood, 0.85)],
            ),
            rect_region(
                "salt-east",
                Bounds(700_000., 0., 1_400_000., 900_000.),
                Relief::Plain,
                Warmth::Tropical,
                Wetness::SemiArid,
                0.,
                150.,
                vec![(SupportKind::Salt, 0.85)],
            ),
        ],
        ..Default::default()
    };
    let water = WaterNetwork::default();
    let magic = Magic::from_products(vec![]);
    let west_id = Id::from_name("west");
    let east_id = Id::from_name("east");
    let chron = WorldChronicle {
        peoples: vec![
            simple_people("west", Ancestry::Elf, 0, 0.6, Governance::Council),
            simple_people("east", Ancestry::Human, 1, 0.6, Governance::Kingship),
        ],
        places: vec![
            simple_place(
                "sacred-grove",
                [620_000., 450_000.],
                PlaceRole::SacredSeat,
                Some(west_id),
                vec![west_id],
                vec![],
            ),
            simple_place(
                "conquered-east",
                [850_000., 450_000.],
                PlaceRole::HomelandSeat,
                Some(east_id),
                vec![east_id, west_id],
                vec![ChronicleEvent {
                    era: Era::ContactAndEmpires,
                    years_ago: 800,
                    place: Id::from_name("conquered-east"),
                    kind: EventKind::Conquered {
                        by_realm: Id::from_name("r1"),
                        substrate_people: Some(west_id),
                    },
                    summary: "Conquered".into(),
                }],
            ),
        ],
        ..Default::default()
    };
    let inputs = CultureInputs {
        kernel: &k,
        frame,
        wrap: None,
        terrain: None,
        continents: &continents,
        natural: &natural,
        biomes: None,
        cover: None,
        wildlife: None,
        water: &water,
        magic: &magic,
        families: None,
        chronicle: Some(&chron),
        lineage: Lineage::of_world(53),
        seed: 53,
    };
    let low_reach = Cultures::generate_formed(
        &inputs,
        &CultureControls {
            faith_reach: 0.15,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let high_reach = Cultures::generate_formed(
        &inputs,
        &CultureControls {
            faith_reach: 0.95,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let spread_area = |c: &Cultures| -> f64 {
        c.faith_extents
            .iter()
            .filter(|fe| c.get_faith(fe.faith).is_some_and(|f| f.spreading))
            .map(|fe| fe.area_km2)
            .sum()
    };
    assert!(
        spread_area(&high_reach) > spread_area(&low_reach),
        "higher faith_reach must grow spreading faith area"
    );
    assert!(
        high_reach.faiths.iter().any(|f| !f.syncretic_of.is_empty()),
        "non-exclusive Grove spreading over Salt ancestral faith must produce a Syncretic faith"
    );
    assert!(
        high_reach
            .faiths
            .iter()
            .any(|f| f.parent.is_some() && f.syncretic_of.is_empty()),
        "conquered substrate overlap must produce a causal schism"
    );
    // Region refinement inherits cast and clips to sub-frame.
    let sub_frame = Bounds(0., 0., 1_100_000., 1_000_000.);
    let sub_cont = Continents {
        land: vec![landmass("sub", sub_frame)],
        ..Default::default()
    };
    let sub_inputs = CultureInputs {
        frame: sub_frame,
        continents: &sub_cont,
        ..inputs
    };
    let inherited =
        Cultures::generate_formed(&sub_inputs, &CultureControls::default(), Some(&high_reach))
            .unwrap();
    assert_eq!(inherited.folk.len(), high_reach.folk.len());
    assert!(!inherited.lands.is_empty());
}

fn ridge_terrain(frame: Bounds, mountain_box: Bounds) -> crate::elevation::Terrain {
    use crate::{
        elevation::{RegionalGrade, Terrain},
        landforms::Landforms,
        structure::Structure,
    };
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
        seed: 17,
        roughness: 0.,
        continents: Arc::new(Continents {
            land: vec![landmass("inland", pad)],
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

fn trunk_river(a: Point, b: Point) -> WaterNetwork {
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

#[test]
fn culture_land_and_hub_halos_deform_along_valley_and_arrest_at_mountain_and_river() {
    use crate::civilization::chronicle::{
        CandidateLocus, ChronicleCorridor, CorridorKind, EdgeMode, LocusKind,
    };
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 900_000., 800_000.);
    let natural = NaturalRegions {
        regions: vec![rect_region(
            "plain",
            frame,
            Relief::Plain,
            Warmth::Temperate,
            Wetness::Humid,
            0.,
            130.,
            vec![],
        )],
        ..Default::default()
    };
    let terrain = ridge_terrain(frame, Bounds(485_000., -100_000., 610_000., 900_000.));
    let water = trunk_river([0., 388_000.], [560_000., 388_000.]);
    let magic = Magic::from_products(vec![]);

    let hub = [445_000., 405_000.];
    let west_market = [160_000., 405_000.];
    let east_seat = [830_000., 405_000.];
    let p1 = Id::from_name("west-folk");
    let p2 = Id::from_name("east-folk");
    let p3 = Id::from_name("river-folk");
    let loc_w = Id::from_name("loc-west");
    let loc_e = Id::from_name("loc-east");
    let make_locus = |id: Id, at: Point| CandidateLocus {
        id,
        at,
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
    };
    let mut hp1 = simple_people("west-folk", Ancestry::Human, 0, 0.85, Governance::Merchants);
    hp1.seat_locus = Some(loc_w);
    let mut hp2 = simple_people("east-folk", Ancestry::Human, 0, 0.75, Governance::Kingship);
    hp2.seat_locus = Some(loc_e);
    let mut hp3 = simple_people(
        "river-folk",
        Ancestry::Halfling,
        0,
        0.85,
        Governance::Council,
    );
    hp3.seat_locus = Some(loc_w);

    let chron = WorldChronicle {
        loci: vec![make_locus(loc_w, hub), make_locus(loc_e, east_seat)],
        peoples: vec![hp1, hp2, hp3],
        places: vec![
            simple_place(
                "river-gate",
                hub,
                PlaceRole::Entrepot,
                Some(p1),
                vec![p1, p2, p3],
                vec![],
            ),
            simple_place(
                "downriver-port",
                west_market,
                PlaceRole::HomelandSeat,
                Some(p3),
                vec![p3],
                vec![],
            ),
        ],
        corridors: vec![ChronicleCorridor {
            from: Id::from_name("river-gate"),
            to: Id::from_name("downriver-port"),
            mode: EdgeMode::River,
            kind: CorridorKind::Trade,
            volume: 1.0,
            peoples: vec![p1, p3],
            realms: vec![],
            waypoints: vec![hub, west_market],
        }],
        ..Default::default()
    };

    let cultures = Cultures::generate_formed(
        &CultureInputs {
            kernel: &k,
            frame,
            wrap: None,
            terrain: Some(&terrain),
            continents: &terrain.continents,
            natural: &natural,
            biomes: None,
            cover: None,
            wildlife: None,
            water: &water,
            magic: &magic,
            families: None,
            chronicle: Some(&chron),
            lineage: Lineage::of_world(47),
            seed: 47,
        },
        &CultureControls {
            contact: 0.9,
            ..Default::default()
        },
        None,
    )
    .unwrap();

    let blend = cultures.blends.first().expect("entrepot blend formed");
    let bb = k.bounds(&blend.geometry).unwrap();
    let west_reach = hub[0] - bb.0;
    let east_reach = bb.2 - hub[0];
    let north_reach = bb.3 - hub[1];
    let south_reach = hub[1] - bb.1;
    assert!(
        west_reach > 1.6 * east_reach,
        "hub blend halo must reach >1.6x further along river corridor than into 2600m mountain wall: west={west_reach:.0} m east={east_reach:.0} m"
    );
    assert!(
        north_reach > 1.2 * south_reach,
        "wide trunk river should retard southward hub blend halo: north={north_reach:.0} m south={south_reach:.0} m"
    );

    // Euclidean midpoint between hub (445 km) and east_seat (830 km) is x = 637.5 km
    // (east of the 485..610 km mountain wall), but continuous mountain toll/drag arrests
    // western cultures inside the mountain spine so east-folk holds the eastern plain.
    let ix = cultures.lookup(&k).unwrap();
    assert_eq!(
        ix.at([640_000., 405_000.])
            .unwrap()
            .map(|f| f.people.parent.unwrap_or(f.people.id)),
        Some(p2),
        "eastern plain just past mountain spine must belong to east-folk rather than Euclidean west midpoint"
    );
}
