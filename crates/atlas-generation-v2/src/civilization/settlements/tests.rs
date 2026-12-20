//! Unit tests for off-lattice `settlements` on small constructed inputs.
use super::*;
use crate::{
    civilization::{
        ancestries::Ancestry,
        chronicle::{
            ActivatedPlace, CandidateLocus, ChronicleEvent, Era, EventKind, HistoricPeople,
            LocusKind, PlaceCause, PlacePresence, PlaceRole, PlaceStatus, PresenceOrigin,
            WorldChronicle,
        },
        peoples::{
            Building, CommonTongue, Cultures, Devotion, Faith, FaithExtent, Folk, FolkRank,
            Governance, HeartlandExtent, Kinship, LandExtent, Pattern, Rite, Ways,
        },
    },
    continents::{LandOrigin, Landmass},
    crafts::Magic,
    ecology::{
        Atmosphere, Character, Conditions, Dangerous, Edge, Link, NaturalRegion, NaturalRegions,
        Peril, Relief, ResourceKind, ResourceSite, Resources, Warmth, Wetness, Wildlife,
    },
    hydrology::{Outlet, OutletKind, Reach, WaterNetwork},
    languages::{self, Voice},
};
use atlas_map::regions::rectangle;
use crate::materials::Commodity;
use atlas_spatial::geometry::NativeGeos;
use std::sync::Arc;

fn rect_region(
    name: &str,
    b: Bounds,
    relief: Relief,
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
            warmth: Warmth::Temperate,
            wetness: Wetness::Humid,
        },
        share: 1.0,
        conditions: Conditions {
            air: Atmosphere {
                mean_c: 14.,
                seasonal_range_c: 16.,
                annual_mm: 900.,
                ..Default::default()
            },
            height_m,
            low_m: height_m - 40.,
            high_m: height_m + 80.,
            slope: 0.02,
            valley: [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)],
            coast_km,
            floodplain: 0.12,
            ..Default::default()
        },
    }
}

fn nucleated_ways() -> Ways {
    Ways {
        livings: [0.70, 0.12, 0.10, 0.06, 0.02],
        pattern: Pattern::Nucleated,
        urbanism: 0.22,
        governance: Governance::Kingship,
        kinship: Kinship::Household,
        building: Building::Stone,
        rite: Rite::Burial,
        crafts: vec![],
        terraces: false,
        irrigation: true,
        seafaring: 0.5,
    }
}

fn mobile_ways() -> Ways {
    Ways {
        livings: [0.05, 0.78, 0.02, 0.15, 0.0],
        pattern: Pattern::Mobile,
        urbanism: 0.04,
        governance: Governance::Khanate,
        kinship: Kinship::Clan,
        building: Building::Hide,
        rite: Rite::Exposure,
        crafts: vec![],
        terraces: false,
        irrigation: false,
        seafaring: 0.0,
    }
}

fn make_folk(id: Id, origin: Point, family: Id, ways: Ways, openness: f64) -> Folk {
    Folk {
        id,
        parent: None,
        rank: FolkRank::People,
        family,
        ancestry: Ancestry::Human,
        origin,
        voice: Voice::simple(crate::languages::BaseVoice::Fjords, 1),
        ways,
        focus: None,
        name: None,
        branch: None,
        folk_kind: None,
        openness,
        blended_from: vec![],
        cause: None,
        cause_id: Some(id),
    }
}

/// Constructed test fixture with:
/// - Continent A (`0..1_200 km × 200..800 km`):
///   - `r0` (0..400 km): nucleated isolationist heartland (`openness = 0.15`), with a seat
///   - `r1` (400..800 km): open blended river-port country (`openness = 0.80`) + CommonTongue
///   - `r2` (800..1_050 km): `Pattern::Mobile` nomadic steppe with a non-anchored seat
///   - `r3` (1_050..1_200 km): unpeopled dangerous dragon badlands
/// - Continent B (`2_150..2_550 km × 200..800 km`, separated by 950 km open ocean > 650 km):
///   - `r4`: distant eastern metropolis (must NOT be `satellite_of` target for Continent A!)
struct SettlementFixture {
    frame: Bounds,
    outline: Geometry,
    continents: Continents,
    natural: NaturalRegions,
    water: WaterNetwork,
    resources: Resources,
    wildlife: Wildlife,
    cultures: Cultures,
    chronicle: WorldChronicle,
    folk_iso: Id,
    common_tongue_id: Id,
    iso_seat_id: Id,
    port_seat_id: Id,
    mobile_seat_id: Id,
    east_seat_id: Id,
    keep_id: Id,
}

impl SettlementFixture {
    fn build() -> Self {
        let frame = Bounds(0., 0., 2_600_000., 1_000_000.);
        let outline = rectangle(frame);
        let cont_a = rectangle(Bounds(0., 200_000., 1_200_000., 800_000.));
        let cont_b = rectangle(Bounds(2_150_000., 200_000., 2_550_000., 800_000.));
        let continents = Continents {
            land: vec![
                Arc::new(Landmass {
                    id: Id::from_name("cont-a"),
                    origin: LandOrigin::default(),
                    geometry: cont_a,
                    pinned: false,
                    reaches: Vec::new(),
                }),
                Arc::new(Landmass {
                    id: Id::from_name("cont-b"),
                    origin: LandOrigin::default(),
                    geometry: cont_b,
                    pinned: false,
                    reaches: Vec::new(),
                }),
            ],
            ..Default::default()
        };

        let r0_b = Bounds(0., 200_000., 400_000., 800_000.);
        let r1_b = Bounds(400_000., 200_000., 800_000., 800_000.);
        let r2_b = Bounds(800_000., 200_000., 1_050_000., 800_000.);
        let r3_b = Bounds(1_050_000., 200_000., 1_200_000., 800_000.);
        let r4_b = Bounds(2_150_000., 200_000., 2_550_000., 800_000.);

        let natural = NaturalRegions {
            regions: vec![
                rect_region("iso-plain", r0_b, Relief::Plain, 200., 120.),
                rect_region("port-plain", r1_b, Relief::Plain, 400., 80.),
                rect_region("steppe", r2_b, Relief::Upland, 0., 260.),
                rect_region("dragon-badlands", r3_b, Relief::Upland, 0., 420.),
                rect_region("east-plain", r4_b, Relief::Plain, 400., 100.),
            ],
            least_km2: 10_000.,
            links: vec![
                Link {
                    a: 0,
                    b: 1,
                    length_m: 600_000.,
                    edge: Edge::Landform,
                    pass: [400_000., 500_000.],
                    pass_m: 150.,
                },
                Link {
                    a: 1,
                    b: 2,
                    length_m: 600_000.,
                    edge: Edge::Landform,
                    pass: [800_000., 500_000.],
                    pass_m: 320.,
                },
                Link {
                    a: 2,
                    b: 3,
                    length_m: 600_000.,
                    edge: Edge::Landform,
                    pass: [1_050_000., 500_000.],
                    pass_m: 500.,
                },
            ],
            bodies: vec![],
        };

        let line = |pts: &[[f64; 2]]| Geometry::LineString {
            coordinates: pts.iter().map(|&p| Position::XY(p)).collect(),
        };
        let water = WaterNetwork {
            reaches: vec![
                Reach {
                    id: Id::from_name("port-river"),
                    pinned: false,
                    downstream: None,
                    outlet: Outlet {
                        id: Id::from_name("port-river"),
                        kind: OutletKind::Ocean,
                        position: [600_000., 200_000.],
                    },
                    geometry: line(&[[600_000., 760_000.], [600_000., 200_000.]]),
                    contributing_area_m2: 1e10,
                    runoff_m3_s: 280.,
                    perennial: true,
                    width_m: 90.,
                    depth_m: 2.5,
                    stages_m: [90., 5.],
                    slope: 0.001,
                    metric: false,
                },
                Reach {
                    id: Id::from_name("regional-barge"),
                    pinned: false,
                    downstream: None,
                    outlet: Outlet {
                        id: Id::from_name("regional-barge"),
                        kind: OutletKind::Ocean,
                        position: [480_000., 200_000.],
                    },
                    geometry: line(&[[480_000., 680_000.], [480_000., 200_000.]]),
                    contributing_area_m2: 2e9,
                    runoff_m3_s: 40.,
                    perennial: true,
                    width_m: 35.,
                    depth_m: 1.0,
                    stages_m: [60., 5.],
                    slope: 0.001,
                    metric: false,
                },
            ],
            ..Default::default()
        };

        let resources = Resources {
            sites: vec![ResourceSite {
                id: Id::from_name("local-spring"),
                source: Id::from_name("aquifer"),
                kind: ResourceKind::Spring,
                geometry: rectangle(Bounds(520_000., 450_000., 530_000., 460_000.)),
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
            }],
            ..Default::default()
        };

        let wildlife = Wildlife {
            dangerous: vec![Dangerous {
                id: Id::from_name("dragon-zone"),
                species: Id::from_name("red-dragon"),
                peril: Peril::Kills,
                how: 0.9,
                geometry: rectangle(r3_b),
            }],
            ..Default::default()
        };

        let fam_iso = Id::from_name("fam-iso");
        let fam_open = Id::from_name("fam-open");
        let fam_mob = Id::from_name("fam-mob");
        let fam_east = Id::from_name("fam-east");

        let folk_iso = Id::from_name("folk-iso");
        let folk_open = Id::from_name("folk-open");
        let folk_mobile = Id::from_name("folk-mobile");
        let folk_east = Id::from_name("folk-east");
        let common_tongue_id = Id::from_name("koine-port");

        let faith_iso = Id::from_name("faith-iso");
        let faith_open = Id::from_name("faith-open");

        let iso_seat_id = Id::from_name("seat-iso");
        let port_seat_id = Id::from_name("seat-port");
        let mobile_seat_id = Id::from_name("seat-mobile");
        let east_seat_id = Id::from_name("seat-east");
        let keep_id = Id::from_name("border-keep");

        let cultures = Cultures {
            folk: vec![
                make_folk(
                    folk_iso,
                    [200_000., 500_000.],
                    fam_iso,
                    nucleated_ways(),
                    0.15,
                ),
                make_folk(
                    folk_open,
                    [600_000., 500_000.],
                    fam_open,
                    nucleated_ways(),
                    0.80,
                ),
                make_folk(
                    folk_mobile,
                    [920_000., 500_000.],
                    fam_mob,
                    mobile_ways(),
                    0.45,
                ),
                make_folk(
                    folk_east,
                    [2_350_000., 500_000.],
                    fam_east,
                    nucleated_ways(),
                    0.65,
                ),
            ],
            faiths: vec![
                Faith {
                    id: faith_iso,
                    parent: None,
                    devotion: Devotion::Ancestors,
                    origin: [200_000., 500_000.],
                    voice: Voice::simple(crate::languages::BaseVoice::Fjords, 2),
                    vow: false,
                    spreading: false,
                    name: None,
                    exclusiveness: 0.7,
                    syncretic_of: vec![],
                    cause: None,
                    cause_id: Some(folk_iso),
                },
                Faith {
                    id: faith_open,
                    parent: None,
                    devotion: Devotion::Sky,
                    origin: [600_000., 500_000.],
                    voice: Voice::simple(crate::languages::BaseVoice::Fjords, 3),
                    vow: false,
                    spreading: true,
                    name: None,
                    exclusiveness: 0.3,
                    syncretic_of: vec![],
                    cause: None,
                    cause_id: Some(folk_open),
                },
            ],
            languages: vec![
                languages::Family {
                    id: fam_iso,
                    homeland: [200_000., 500_000.],
                    voice: Voice::simple(crate::languages::BaseVoice::Fjords, 10),
                    homeground: languages::Homeground {
                        temperature_c: 14.,
                        rainfall_mm: 900.,
                        height_m: 120.,
                        river: false,
                    },
                    expansion: None,
                    kept: 1.0,
                },
                languages::Family {
                    id: fam_open,
                    homeland: [600_000., 500_000.],
                    voice: Voice::simple(crate::languages::BaseVoice::Costa, 11),
                    homeground: languages::Homeground {
                        temperature_c: 14.,
                        rainfall_mm: 900.,
                        height_m: 80.,
                        river: true,
                    },
                    expansion: None,
                    kept: 1.0,
                },
                languages::Family {
                    id: fam_mob,
                    homeland: [920_000., 500_000.],
                    voice: Voice::simple(crate::languages::BaseVoice::Wadis, 12),
                    homeground: languages::Homeground {
                        temperature_c: 12.,
                        rainfall_mm: 400.,
                        height_m: 260.,
                        river: false,
                    },
                    expansion: None,
                    kept: 1.0,
                },
                languages::Family {
                    id: fam_east,
                    homeland: [2_350_000., 500_000.],
                    voice: Voice::simple(crate::languages::BaseVoice::Marches, 13),
                    homeground: languages::Homeground {
                        temperature_c: 14.,
                        rainfall_mm: 900.,
                        height_m: 100.,
                        river: false,
                    },
                    expansion: None,
                    kept: 1.0,
                },
            ],
            common_tongues: vec![CommonTongue {
                id: common_tongue_id,
                hub: port_seat_id,
                voice: Voice::simple(crate::languages::BaseVoice::Costa, 99),
                cause: "Port trade koine".into(),
                geometry: rectangle(r1_b),
            }],
            frame: Some(frame),
            wrap: None,
            lands: vec![
                LandExtent {
                    culture: folk_iso,
                    geometry: rectangle(r0_b),
                    area_km2: 240_000.,
                },
                LandExtent {
                    culture: folk_open,
                    geometry: rectangle(r1_b),
                    area_km2: 240_000.,
                },
                LandExtent {
                    culture: folk_mobile,
                    geometry: rectangle(r2_b),
                    area_km2: 150_000.,
                },
                LandExtent {
                    culture: folk_east,
                    geometry: rectangle(r4_b),
                    area_km2: 240_000.,
                },
            ],
            heartlands: vec![HeartlandExtent {
                culture: folk_iso,
                openness: 0.15,
                geometry: rectangle(Bounds(50_000., 300_000., 350_000., 700_000.)),
            }],
            faith_extents: vec![
                FaithExtent {
                    faith: faith_iso,
                    geometry: rectangle(r0_b),
                    area_km2: 240_000.,
                },
                FaithExtent {
                    faith: faith_open,
                    geometry: rectangle(r1_b),
                    area_km2: 240_000.,
                },
            ],
            ..Default::default()
        };

        let make_place = |id: Id,
                          at: Point,
                          role: PlaceRole,
                          people: Id,
                          presence: Vec<PlacePresence>,
                          centrality: u32| ActivatedPlace {
            id,
            locus_id: Id::v5(id, b"locus"),
            at,
            primary_role: role,
            roles: vec![role],
            status: PlaceStatus::Living,
            founded_era: Era::Homelands,
            primary_people: Some(people),
            peoples: vec![people],
            presence,
            substrate_language: Some(fam_open),
            realm: Some(Id::v5(id, b"realm")),
            rivals: vec![],
            pinned: false,
            name: None,
            requested_census: None,
            requested_envelope: None,
            site_qualities: vec![],
            causes: vec![PlaceCause {
                kind: "test".into(),
                feature_id: None,
                era: Some(Era::Homelands),
                detail: "Test founding".into(),
            }],
            events: vec![ChronicleEvent {
                era: Era::Homelands,
                years_ago: 900,
                place: id,
                kind: EventKind::Founded { people, role },
                summary: "Founded in test".into(),
            }],
            centrality,
        };

        let mut port_place = make_place(
            port_seat_id,
            [600_000., 260_000.],
            PlaceRole::Entrepot,
            folk_open,
            vec![
                PlacePresence {
                    people: folk_open,
                    share: 0.65,
                    origin: PresenceOrigin::Native,
                },
                PlacePresence {
                    people: folk_mobile,
                    share: 0.35,
                    origin: PresenceOrigin::TradeQuarter,
                },
            ],
            4,
        );
        port_place.roles.push(PlaceRole::ColonialPort);
        port_place.site_qualities = vec![SiteQuality::ShelteredBay, SiteQuality::FirmBank];

        let mut east_place = make_place(
            east_seat_id,
            [2_350_000., 500_000.],
            PlaceRole::HomelandSeat,
            folk_east,
            vec![PlacePresence {
                people: folk_east,
                share: 1.0,
                origin: PresenceOrigin::Native,
            }],
            6,
        );
        east_place.requested_census = Some(140_000);

        let keep_place = make_place(
            keep_id,
            [790_000., 500_000.],
            PlaceRole::ContestedKeep,
            folk_open,
            vec![PlacePresence {
                people: folk_open,
                share: 1.0,
                origin: PresenceOrigin::Native,
            }],
            1,
        );

        let unused_locus = CandidateLocus {
            id: Id::from_name("unused-mine-locus"),
            at: [680_000., 580_000.],
            primary: LocusKind::MineralProvince,
            tags: vec![LocusKind::MineralProvince],
            landmass: Some(0),
            region: Some(1),
            island: false,
            reach: None,
            commodity: Some(Commodity::PreciousMetal),
            partner: None,
            crafts: vec![],
            quality: 0.85,
            causes: vec![PlaceCause {
                kind: "mineral-province".into(),
                feature_id: None,
                era: None,
                detail: "Unused gold ridge".into(),
            }],
            authored: None,
        };

        let chronicle = WorldChronicle {
            loci: vec![unused_locus],
            peoples: vec![HistoricPeople {
                id: folk_open,
                ancestry: Ancestry::Human,
                homeland_region: 1,
                seat_locus: Some(Id::v5(port_seat_id, b"locus")),
                substrate_language: Some(fam_open),
                relict_refuge: None,
                openness: 0.80,
                urbanism: 0.65,
                governance: Governance::Merchants,
            }],
            places: vec![
                make_place(
                    iso_seat_id,
                    [200_000., 500_000.],
                    PlaceRole::HomelandSeat,
                    folk_iso,
                    vec![PlacePresence {
                        people: folk_iso,
                        share: 1.0,
                        origin: PresenceOrigin::Native,
                    }],
                    1,
                ),
                port_place,
                make_place(
                    mobile_seat_id,
                    [920_000., 500_000.],
                    PlaceRole::HomelandSeat,
                    folk_mobile,
                    vec![PlacePresence {
                        people: folk_mobile,
                        share: 1.0,
                        origin: PresenceOrigin::Native,
                    }],
                    1,
                ),
                keep_place,
                east_place,
            ],
            ..Default::default()
        };

        Self {
            frame,
            outline,
            continents,
            natural,
            water,
            resources,
            wildlife,
            cultures,
            chronicle,
            folk_iso,
            common_tongue_id,
            iso_seat_id,
            port_seat_id,
            mobile_seat_id,
            east_seat_id,
            keep_id,
        }
    }

    fn run(
        &self,
        k: &dyn SpatialKernel,
        detail: Detail,
        frame: Bounds,
        controls: &SettlementControls,
        parent: Option<&Settlements>,
    ) -> Settlements {
        let outline = rectangle(frame);
        let magic = Magic::from_products(vec![]);
        let height = |p: Point| -> Result<f64, String> {
            let on_a = p[0] >= 0. && p[0] <= 1_200_000. && p[1] >= 200_000. && p[1] <= 800_000.;
            let on_b =
                p[0] >= 2_150_000. && p[0] <= 2_550_000. && p[1] >= 200_000. && p[1] <= 800_000.;
            Ok(if on_a || on_b { 100. } else { -20. })
        };
        let inputs = SettlementInputs {
            kernel: k,
            frame,
            wrap: None,
            outline: &outline,
            detail,
            scale: crate::scale::ScaleContext::of(
                frame,
                Default::default(),
                None,
                detail != Detail::World,
                None,
            ),
            lineage: Lineage::of_world(42),
            continents: &self.continents,
            natural: &self.natural,
            biomes: None,
            cover: None,
            wildlife: Some(&self.wildlife),
            water: &self.water,
            resources: &self.resources,
            magic: &magic,
            cultures: &self.cultures,
            families: None,
            chronicle: Some(&self.chronicle),
            height: &height,
        };
        let _ = &self.outline;
        Settlements::generate(&inputs, 42, controls, parent).unwrap()
    }
}

#[test]
fn mobile_culture_camps_and_settlement_controls_move_monotonically() {
    let k = NativeGeos::new(1.).unwrap();
    let f = SettlementFixture::build();
    let base = f.run(
        &k,
        Detail::World,
        f.frame,
        &SettlementControls::default(),
        None,
    );

    // Pattern::Mobile non-anchored homeland seat realizes as Order::Camp; nucleated stays City/Town.
    let mobile = base
        .centers
        .iter()
        .find(|s| s.id == f.mobile_seat_id)
        .expect("mobile seat");
    assert_eq!(mobile.order, Order::Camp);
    assert_eq!(mobile.role, SettlementRole::Camp);

    let nucleated = base
        .centers
        .iter()
        .find(|s| s.id == f.iso_seat_id)
        .expect("nucleated seat");
    assert!(nucleated.order >= Order::Town);

    // Non-central ContestedKeep stays small and visible on World.
    let keep = base
        .centers
        .iter()
        .find(|s| s.id == f.keep_id)
        .expect("keep");
    assert!(keep.census.unwrap() <= 3_600);

    // Rural density is positive on peopled plains and strictly zero on dangerous badlands.
    assert!(base.rural_at([200_000., 500_000.]) > 10.);
    assert_eq!(base.rural_at([1_120_000., 500_000.]), 0.);
    assert!(base.market_at([600_000., 500_000.]).is_some());
    assert_settlement_controls_monotonic(&k, &f);
}

fn assert_settlement_controls_monotonic(k: &NativeGeos, f: &SettlementFixture) {
    let low_u = f.run(
        k,
        Detail::World,
        f.frame,
        &SettlementControls {
            urbanization: 0.1,
            ..Default::default()
        },
        None,
    );
    let high_u = f.run(
        k,
        Detail::World,
        f.frame,
        &SettlementControls {
            urbanization: 0.95,
            ..Default::default()
        },
        None,
    );
    let sum_pop = |s: &Settlements| -> u64 { s.centers.iter().filter_map(|c| c.census).sum() };
    assert!(sum_pop(&high_u) > sum_pop(&low_u));

    let low_c = f.run(
        k,
        Detail::World,
        f.frame,
        &SettlementControls {
            concentration: 0.0,
            ..Default::default()
        },
        None,
    );
    let high_c = f.run(
        k,
        Detail::World,
        f.frame,
        &SettlementControls {
            concentration: 1.0,
            ..Default::default()
        },
        None,
    );
    let ratio = |s: &Settlements| {
        let port = s
            .centers
            .iter()
            .find(|c| c.id == f.port_seat_id)
            .unwrap()
            .census
            .unwrap() as f64;
        let iso = s
            .centers
            .iter()
            .find(|c| c.id == f.iso_seat_id)
            .unwrap()
            .census
            .unwrap() as f64;
        port / iso.max(1.)
    };
    assert!(
        ratio(&high_c) > ratio(&low_c),
        "higher concentration should widen port/iso ratio ({:.2} vs {:.2})",
        ratio(&high_c),
        ratio(&low_c)
    );

    // Interaction control boosts site-rich port relative to plain seat.
    let low_i = f.run(
        k,
        Detail::World,
        f.frame,
        &SettlementControls {
            interaction: 0.0,
            ..Default::default()
        },
        None,
    );
    let high_i = f.run(
        k,
        Detail::World,
        f.frame,
        &SettlementControls {
            interaction: 1.0,
            ..Default::default()
        },
        None,
    );
    assert!(ratio(&high_i) > ratio(&low_i));

    // Compactness control shrinks footprint area monotonically via forming::halo.
    let loose = f.run(
        k,
        Detail::World,
        f.frame,
        &SettlementControls {
            compactness: 0.1,
            ..Default::default()
        },
        None,
    );
    let tight = f.run(
        k,
        Detail::World,
        f.frame,
        &SettlementControls {
            compactness: 0.95,
            ..Default::default()
        },
        None,
    );
    let area_of = |s: &Settlements, id: Id| {
        let env = &s.centers.iter().find(|c| c.id == id).unwrap().envelope;
        assert!(!matches!(env, Geometry::Point { .. }));
        k.area(env).unwrap()
    };
    assert!(area_of(&tight, f.port_seat_id) < area_of(&loose, f.port_seat_id));
}

#[test]
fn isolationist_heartland_stays_pure_and_port_preserves_common_tongue() {
    let k = NativeGeos::new(1.).unwrap();
    let f = SettlementFixture::build();
    let s = f.run(
        &k,
        Detail::World,
        f.frame,
        &SettlementControls::default(),
        None,
    );

    // Isolationist heartland seat stays >= 90% own folk (no straight-line foreign injection!).
    let iso = s.centers.iter().find(|c| c.id == f.iso_seat_id).unwrap();
    let own_share = iso
        .community
        .peoples
        .iter()
        .find(|(id, _)| *id == f.folk_iso)
        .map_or(0., |(_, sh)| *sh);
    assert!(
        own_share >= 0.90,
        "isolationist heartland must stay >=90% own folk (got {own_share})"
    );

    // Blended port keeps multi-culture presence AND CommonTongue in tongues!
    let port = s.centers.iter().find(|c| c.id == f.port_seat_id).unwrap();
    assert!(
        port.community.peoples.len() >= 2,
        "blended port should report multiple peoples ({:?})",
        port.community.peoples
    );
    assert!(
        port.community
            .tongues
            .iter()
            .any(|(id, _)| *id == f.common_tongue_id),
        "blended port should report CommonTongue in community.tongues ({:?})",
        port.community.tongues
    );
}

#[test]
fn satellite_of_respects_ocean_barrier_and_requests_preserve_order() {
    let k = NativeGeos::new(1.).unwrap();
    let f = SettlementFixture::build();

    let village_req = SettlementRequest {
        id: Id::from_name("req-village"),
        name: "Millbrook".into(),
        center: [650_000., 450_000.],
        radius_m: 5_000.,
        role: Some(SettlementRole::Farming),
        census: Some(850),
        envelope: None,
        siting: Siting::Anywhere,
    };
    let camp_req = SettlementRequest {
        id: Id::from_name("req-camp"),
        name: "Windcamp".into(),
        center: [900_000., 600_000.],
        radius_m: 5_000.,
        role: Some(SettlementRole::Camp),
        census: None,
        envelope: None,
        siting: Siting::Anywhere,
    };
    let s = f.run(
        &k,
        Detail::World,
        f.frame,
        &SettlementControls {
            requests: vec![village_req.clone(), camp_req.clone()],
            ..Default::default()
        },
        None,
    );

    // Authored requests preserve requested census and order (never forced to Order::City!).
    let v = s.centers.iter().find(|c| c.id == village_req.id).unwrap();
    assert_eq!(v.census, Some(850));
    assert_eq!(v.order, Order::Village);
    let camp = s.centers.iter().find(|c| c.id == camp_req.id).unwrap();
    assert_eq!(camp.order, Order::Camp);
    assert_eq!(camp.role, SettlementRole::Camp);

    // Continent A's greatest seat must NOT become satellite_of Continent B's Metropolis across
    // the 950 km open ocean!
    let port = s.centers.iter().find(|c| c.id == f.port_seat_id).unwrap();
    assert_ne!(
        port.satellite_of,
        Some(f.east_seat_id),
        "Continent A port must not link across 950 km open ocean to Continent B metropolis"
    );
    // Meanwhile Millbrook on Continent A links to a higher-order place on Continent A.
    assert!(v.satellite_of.is_some());
    assert_ne!(v.satellite_of, Some(f.east_seat_id));
}

#[test]
fn region_refinement_preserves_world_places_populates_peopled_and_scales_with_abundance() {
    let k = NativeGeos::new(1.).unwrap();
    let f = SettlementFixture::build();
    let world = f.run(
        &k,
        Detail::World,
        f.frame,
        &SettlementControls::default(),
        None,
    );

    // Region covers port-plain (peopled), steppe (mobile), and dragon-badlands (unpeopled/danger).
    let reg_frame = Bounds(400_000., 200_000., 1_200_000., 800_000.);
    let sparse = f.run(
        &k,
        Detail::Region,
        reg_frame,
        &SettlementControls {
            abundance: 0.1,
            ..Default::default()
        },
        Some(&world),
    );
    let dense = f.run(
        &k,
        Detail::Region,
        reg_frame,
        &SettlementControls {
            abundance: 0.95,
            ..Default::default()
        },
        Some(&world),
    );

    // Every World place inside reg_frame survives with identical Id, census, and chronicle.
    for wp in world
        .centers
        .iter()
        .filter(|c| in_frame(reg_frame, c.center))
    {
        let kept = dense
            .centers
            .iter()
            .find(|c| c.id == wp.id)
            .expect("parent world place kept");
        assert_eq!(kept.census, wp.census);
        assert_eq!(kept.chronicle, wp.chronicle);
    }

    // Abundance monotonically increases regional lesser place count.
    assert!(
        dense.centers.len() > sparse.centers.len(),
        "higher abundance should produce more regional places ({} vs {})",
        dense.centers.len(),
        sparse.centers.len()
    );

    // Region adds MarketTowns, Villages, and nomadic Camps, and ZERO places in dangerous badlands!
    assert!(dense.centers.iter().any(|c| c.order == Order::MarketTown));
    assert!(dense.centers.iter().any(|c| c.order == Order::Village));
    assert!(dense
        .centers
        .iter()
        .any(|c| c.order == Order::Camp && c.id != f.mobile_seat_id));
    for c in &dense.centers {
        assert!(
            c.center[0] < 1_050_000.,
            "no regional settlement may be placed in unpeopled dangerous badlands (at {:?})",
            c.center
        );
    }
}
