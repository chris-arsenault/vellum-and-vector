use super::*;
use crate::civilization::{Passage, PlaceKind, Way};
use crate::geography::Owned;
use atlas_catalogue::Closed;
use atlas_map::{regions::rectangle, Bounds};
use atlas_spatial::geometry::NativeGeos;

/// A city's civic order draws the works it raises, a city without water raises no
/// harbour, and a work it inherits as a regional place is never raised again.
#[test]
fn major_works_follow_civic_order_water_and_inheritance() {
    assert_eq!(atlas_catalogue::check_closed::<UrbanWorkKind>(), Ok(()));
    let first = |ground: &WorkGround| {
        let mut n = BTreeMap::new();
        for seed in 0..400 {
            let draw = Chance::for_seed(seed, "works-test");
            for work in draw.items(&URBAN_WORKS, [2., 0.], ground, 2) {
                *n.entry(work.entry.key).or_insert(0usize) += 1;
            }
        }
        n
    };
    let dry_temple = first(&WorkGround {
        civic_order: CivicOrder::Theocracy,
        has_water: false,
        practises_craft: false,
        inherited: vec![PlaceKind::Academy],
    });
    let count = |n: &BTreeMap<UrbanWorkKind, usize>, k| n.get(&k).copied().unwrap_or(0);
    assert_eq!(count(&dry_temple, UrbanWorkKind::GrandHarbor), 0);
    assert_eq!(count(&dry_temple, UrbanWorkKind::GreatLibrary), 0);
    assert_eq!(count(&dry_temple, UrbanWorkKind::ArcaneSanctum), 0);
    let wet_merchants = first(&WorkGround {
        civic_order: CivicOrder::MerchantCouncil,
        has_water: true,
        practises_craft: false,
        inherited: Vec::new(),
    });
    assert!(
        count(&dry_temple, UrbanWorkKind::Cathedral)
            > 2 * count(&wet_merchants, UrbanWorkKind::Cathedral),
        "{dry_temple:?} against {wet_merchants:?}"
    );
    assert!(
        count(&wet_merchants, UrbanWorkKind::GrandHarbor)
            > count(&wet_merchants, UrbanWorkKind::Colossus),
        "{wet_merchants:?}"
    );
}

/// A district's role draws the hotspots serving it, and a dry district holds no wharf.
#[test]
fn hotspots_follow_district_role_and_water() {
    assert_eq!(atlas_catalogue::check_closed::<HotspotKind>(), Ok(()));
    let tally = |ground: &HotspotGround| {
        let mut n = BTreeMap::new();
        for seed in 0..400 {
            let draw = Chance::for_seed(seed, "hotspots-test");
            if let Some(h) = draw.item(&HOTSPOTS, [1., 0.], ground) {
                *n.entry(h.entry.key).or_insert(0usize) += 1;
            }
        }
        n
    };
    let learned = tally(&HotspotGround {
        role: EconomicRole::Learned,
        has_water: false,
        practises_craft: false,
    });
    let count = |n: &BTreeMap<HotspotKind, usize>, k| n.get(&k).copied().unwrap_or(0);
    assert_eq!(count(&learned, HotspotKind::Wharf), 0);
    assert_eq!(count(&learned, HotspotKind::CraftSanctum), 0);
    let learned_share =
        count(&learned, HotspotKind::Scriptorium) + count(&learned, HotspotKind::Shrine);
    assert!(learned_share > 200, "{learned:?}");
    let freight = tally(&HotspotGround {
        role: EconomicRole::Freight,
        has_water: true,
        practises_craft: false,
    });
    assert!(
        count(&freight, HotspotKind::Wharf) > 4 * count(&learned, HotspotKind::Wharf).max(5),
        "{freight:?}"
    );
}

#[test]
fn urban_catalogues_are_closed() {
    use atlas_catalogue::check_closed;
    assert_eq!(check_closed::<CivicOrder>(), Ok(()));
    assert_eq!(check_closed::<EconomicRole>(), Ok(()));
    assert_eq!(check_closed::<SocialCharacter>(), Ok(()));
    assert_eq!(check_closed::<DistrictTrait>(), Ok(()));
    for order in CIVIC_ORDERS.iter() {
        let listed: Vec<_> = order.social_weights.iter().map(|s| s.key).collect();
        assert_eq!(listed, SocialCharacter::ALL, "{:?}", order.entry.key);
    }
    for craft in crate::crafts::Craft::ALL {
        assert_eq!(DistrictTrait::of_craft(craft).item().craft(), Some(craft));
    }
}

/// A temple-governed city with a sacred founding draws theocracy; a king's stronghold
/// that was a realm's seat draws the orders kingship favours, the princely seat most.
#[test]
fn civic_order_follows_tradition_role_and_chronicle() {
    use crate::civilization::{Governance, SettlementRole};
    use atlas_catalogue::Level;
    let tally = |governance: Level<Governance>, role, mark: ChronicleMark| {
        let ground = CivicGround {
            governance: vec![governance],
            role,
            functions: Vec::new(),
            marks: vec![mark],
            prosperity: 0.5,
        };
        let mut n = BTreeMap::new();
        for seed in 0..400 {
            let order = Chance::for_seed(seed, "civic-test")
                .item(&CIVIC_ORDERS, [1., 0.], &ground)
                .unwrap();
            *n.entry(order.entry.key).or_insert(0usize) += 1;
        }
        n
    };
    let count = |n: &BTreeMap<CivicOrder, usize>, k| n.get(&k).copied().unwrap_or(0);
    let temple = tally(
        Level::new(Governance::Temple, 0.9),
        SettlementRole::Sanctuary,
        ChronicleMark::SacredFounded,
    );
    assert!(count(&temple, CivicOrder::Theocracy) > 300, "{temple:?}");
    let king = tally(
        Level::new(Governance::Kingship, 0.9),
        SettlementRole::Stronghold,
        ChronicleMark::RealmSeat,
    );
    let princely = count(&king, CivicOrder::PrincelySeat);
    let ruled =
        princely + count(&king, CivicOrder::Autocracy) + count(&king, CivicOrder::SlaveHolding);
    assert!(ruled > 340, "{king:?}");
    assert!(king.values().all(|n| *n <= princely), "{king:?}");
    assert!(count(&king, CivicOrder::Theocracy) < 20, "{king:?}");
}

/// A port district on the arriving roads draws freight; a wealthy upwind district off
/// the roads draws learned services. Under slave-holding, wet and hazardous poor ground
/// draws tenements; under a princely seat, wealthy dry upwind ground draws estates.
#[test]
fn district_role_and_social_character_follow_ground_and_order() {
    let base = UrbanGround::default();
    let wet = UrbanGround {
        wetness: 0.9,
        hazard: 0.6,
        ..base
    };
    fn ground(
        g: &UrbanGround,
        civic_order: CivicOrder,
        port: bool,
        [arrivals, wealth, upwind]: [f64; 3],
    ) -> DistrictGround {
        DistrictGround {
            arrivals,
            industrial: false,
            food: false,
            port,
            downwind: 0.,
            upwind,
            wealth,
            development: 0.5,
            contact: 0.1,
            density: 0.5,
            civic_order,
            wealth_spread: civic_order.item().posture.wealth_spread,
            wetness: g.wetness,
            soil_depth_m: g.soil_depth_m,
            fertility: g.fertility,
            wind_shelter: g.wind_shelter,
            hazard: g.hazard,
            woodland: g.woodland,
            earlier_roles: Vec::new(),
            earlier_characters: Vec::new(),
            diversity: 0.72,
        }
    }
    let roles = |d: &DistrictGround| {
        let mut n = BTreeMap::new();
        for seed in 0..400 {
            let draw = Chance::for_seed(seed, "district-test");
            let role = draw.item(&ECONOMIC_ROLES, [1., 0.], d).unwrap().entry.key;
            let social = draw
                .item(&SOCIAL_CHARACTERS, [2., 0.], d)
                .unwrap()
                .entry
                .key;
            *n.entry(format!("{role:?}")).or_insert(0usize) += 1;
            *n.entry(format!("{social:?}")).or_insert(0usize) += 1;
        }
        n
    };
    let count = |n: &BTreeMap<String, usize>, k: &str| n.get(k).copied().unwrap_or(0);
    let port = roles(&ground(&wet, CivicOrder::SlaveHolding, true, [1., 0.1, 0.]));
    let learned = roles(&ground(
        &base,
        CivicOrder::PrincelySeat,
        false,
        [0., 1., 1.],
    ));
    assert!(
        count(&port, "Freight") > 2 * count(&learned, "Freight").max(10),
        "{port:?} {learned:?}"
    );
    assert!(
        count(&learned, "Learned") > 2 * count(&port, "Learned").max(10),
        "{port:?} {learned:?}"
    );
    assert!(
        count(&port, "Tenements") > 2 * count(&learned, "Tenements").max(10),
        "{port:?} {learned:?}"
    );
    assert!(
        count(&learned, "Estates") > 2 * count(&port, "Estates").max(10),
        "{port:?} {learned:?}"
    );
}

/// A city practises the craft its economy and media favour most often, the faint one
/// rarely, and none about as often as its weight beside them.
#[test]
fn practised_craft_follows_its_weight_and_may_be_none() {
    use crate::crafts::Craft;
    let practice = |craft| CityCraft {
        craft,
        strength: 1.,
        source: None,
        cause: String::new(),
    };
    let open = || vec![(practice(Craft::Fire), 3.0), (practice(Craft::Salt), 0.3)];
    let (mut fire, mut salt, mut none) = (0, 0, 0);
    for seed in 0..400 {
        match draw_practised_craft(open(), Chance::for_seed(seed, "craft-test")).map(|c| c.craft) {
            Some(Craft::Fire) => fire += 1,
            Some(Craft::Salt) => salt += 1,
            None => none += 1,
            Some(other) => panic!("{other:?} was not open"),
        }
    }
    assert!(fire > 4 * salt.max(5), "fire {fire}, salt {salt}");
    assert!((70..=190).contains(&none), "none {none}");
}

fn run_layout(
    input: &UrbanInputs<'_>,
    program: &CityProgram,
    seed: u64,
    c: &LayoutControls,
) -> Result<CityLayout, String> {
    CityLayout::generate(input, &Upstream::of(CityLayout::ID).with(program), seed, c)
}

struct City {
    k: NativeGeos,
    frame: Geometry,
    settlements: Settlements,
    economy: Economy,
    cultures: Cultures,
    ways: RegionalWays,
    places: RegionalPlaces,
    water: WaterNetwork,
}
impl City {
    fn new() -> Self {
        let id = Id::from_name("market seat");
        let s = Settlement {
            reach_m: 8000.,
            development: 0.8,
            census: Some(200_000),
            ..Settlement::new(id, [2000., 2000.], rectangle(Bounds(0., 0., 4000., 4000.)))
        };
        let road = Way {
            id: Id::from_name("west approach"),
            from: id,
            to: Id::NIL,
            geometry: line(&[[-600., 1900.], [1800., 1900.]]),
            mode: Passage::Road,
            use_weight: 2.,
            crossings: vec![],
            causes: vec![],
        };
        Self {
            k: NativeGeos::new(0.001).unwrap(),
            frame: rectangle(Bounds(-500., -500., 4500., 4500.)),
            settlements: Settlements::of(vec![s]),
            economy: Economy::default(),
            cultures: Cultures::default(),
            ways: RegionalWays {
                segments: vec![road],
                ..Default::default()
            },
            places: RegionalPlaces::default(),
            water: WaterNetwork::default(),
        }
    }
    fn inputs(&self) -> UrbanInputs<'_> {
        UrbanInputs {
            kernel: &self.k,
            selection: &self.frame,
            settlements: &self.settlements,
            economy: &self.economy,
            cultures: &self.cultures,
            ways: &self.ways,
            places: &self.places,
            water: &self.water,
            wildlife: None,
            opportunities: &[],
            height: &|p| Ok(36. + 0.01 * p[1]),
            ground: &|_| Ok(UrbanGround::default()),
        }
    }
}
#[test]
fn districts_cover_inhabited_ground_and_reserve_real_gates_and_parks() {
    let city = City::new();
    let input = city.inputs();
    let program = CityProgram::generate(&input, 17, &ProgramControls::default()).unwrap();
    let layout = run_layout(&input, &program, 17, &LayoutControls::default()).unwrap();
    assert!(
        (6..=10).contains(&layout.districts.len()),
        "{}",
        layout.districts.len()
    );
    let area = layout
        .districts
        .iter()
        .map(|d| city.k.area(&d.geometry).unwrap())
        .sum::<f64>();
    assert!(area > 0.88 * 16e6, "{}", area / 16e6);
    let park = layout
        .works
        .iter()
        .find(|w| w.kind == WorkKind::Park)
        .unwrap();
    assert!(city.k.area(&park.geometry).unwrap() > 150_000.);
    for d in &layout.districts {
        assert!(d.population.unwrap() > 0);
        assert!(
            city.k
                .intersection_areas(&d.geometry, std::slice::from_ref(&park.geometry))
                .unwrap()[0]
                < 0.1
        );
    }
    let gate = layout
        .works
        .iter()
        .find(|w| w.kind == WorkKind::Gate)
        .unwrap();
    let road = layout
        .works
        .iter()
        .find(|w| w.id == gate.related[1])
        .unwrap();
    let wall = layout
        .works
        .iter()
        .find(|w| w.id == gate.related[0])
        .unwrap();
    assert!(city.k.distance(&gate.geometry, &road.geometry).unwrap() < 0.01);
    assert!(city.k.distance(&gate.geometry, &wall.geometry).unwrap() > 2.);
    let open = LayoutControls {
        enclosure: 0.,
        ..Default::default()
    };
    let layout = run_layout(&input, &program, 17, &open).unwrap();
    assert!(layout
        .works
        .iter()
        .all(|w| !matches!(w.kind, WorkKind::Gate | WorkKind::Wall)));
}
#[test]
fn program_controls_preserve_pins_and_change_site_demands() {
    let city = City::new();
    let input = city.inputs();
    let s = &input.settlements.centers[0];
    let m = DistrictRequest {
        id: Id::from_name("merchant courts"),
        settlement: s.id,
        center: [1600., 2800.],
        name: None,
        role: Some(EconomicRole::Market),
        social: Some(SocialCharacter::Estates),
    };
    let t = DistrictRequest {
        id: Id::from_name("makers"),
        settlement: s.id,
        center: [3100., 2500.],
        name: None,
        role: Some(EconomicRole::Workshops),
        social: Some(SocialCharacter::Tenements),
    };
    let c = ProgramControls {
        districts: vec![m, t],
        ..Default::default()
    };
    let program = CityProgram::generate(&input, 2, &c).unwrap();
    let market = &program.districts[0];
    let workshop = &program.districts[1];
    assert!(market.demand.trade > workshop.demand.trade * 2.);
    assert!(workshop.demand.density > market.demand.density * 2.);
    assert!(
        workshop.demand.at_site(1., 1., 0., 0.).work
            > workshop.demand.at_site(0., 1., 0., 0.).work * 3.
    );
    assert!(program
        .districts
        .iter()
        .all(|d| d.traits.len() == 1 && d.traits[0].kind == DistrictTrait::Ordinary));
    let c = ProgramControls {
        pins: vec![market.clone()],
        catchment_m: Some(1800.),
        ..Default::default()
    };
    let sparse = CityProgram::generate(&input, 99, &c).unwrap();
    assert!(sparse.districts.len() < program.districts.len() / 2);
    assert_eq!(sparse.districts[0].id, market.id);
    assert_eq!(sparse.districts[0].center, market.center);
}
#[test]
fn empty_selection_produces_no_urban_features() {
    let mut city = City::new();
    city.frame = rectangle(Bounds(4800., 0., 5300., 500.));
    let input = city.inputs();
    let program = CityProgram::generate(&input, 7, &Default::default()).unwrap();
    let layout = run_layout(&input, &program, 7, &Default::default()).unwrap();
    assert!(program.features().is_empty() && layout.features().is_empty());
}

#[test]
fn a_cross_river_journey_requires_a_viable_span() {
    use crate::hydrology::{Outlet, OutletKind, Reach};
    let mut city = City::new();
    city.ways.segments.clear();
    let river = Id::from_name("navigation channel");
    city.water.reaches.push(Reach {
        id: river,
        pinned: true,
        downstream: None,
        outlet: Outlet {
            id: river,
            kind: OutletKind::External,
            position: [2000., 4200.],
        },
        geometry: line(&[[2000., -200.], [2000., 4200.]]),
        contributing_area_m2: 1e8,
        runoff_m3_s: 12.,
        perennial: true,
        width_m: 28.,
        depth_m: 2.,
        stages_m: [31., 30.],
        slope: 0.001,
        metric: true,
    });
    let input = city.inputs();
    let s = &input.settlements.centers[0];
    let c = ProgramControls {
        catchment_m: Some(3100.),
        districts: [[1100., 1800.], [2700., 2200.]]
            .into_iter()
            .enumerate()
            .map(|(i, center)| DistrictRequest {
                id: child(s.id, &format!("bank {i}")),
                settlement: s.id,
                center,
                name: None,
                role: None,
                social: None,
            })
            .collect(),
        ..Default::default()
    };
    let program = CityProgram::generate(&input, 5, &c).unwrap();
    let open = LayoutControls {
        enclosure: 0.,
        park_scale: 0.,
        bridge_span_m: 70.,
        ..Default::default()
    };
    let layout = run_layout(&input, &program, 7, &open).unwrap();
    let bridge = layout
        .works
        .iter()
        .find(|w| w.kind == WorkKind::Bridge)
        .unwrap();
    assert!(bridge.related.contains(&river));
    assert!(city.k.length(&bridge.geometry).unwrap() >= 27.);
    let narrow = LayoutControls {
        bridge_span_m: 8.,
        ..open
    };
    let layout = run_layout(&input, &program, 7, &narrow).unwrap();
    assert!(layout.works.iter().all(|w| w.kind != WorkKind::Bridge));
    let shores = input.selected_water(&s.envelope).unwrap();
    for district in &layout.districts {
        assert!(
            city.k
                .intersection_areas(&district.geometry, std::slice::from_ref(&shores[0].1))
                .unwrap()[0]
                < 0.1
        );
    }
}

#[test]
fn district_boundaries_follow_a_curved_terrain_ridge_instead_of_a_straight_bisector() {
    let mut city = City::new();
    city.ways.segments.clear();
    let ridge = |p: Point| {
        let ridge_x = 2000. + 550. * ((p[1] - 2000.) / 1200.).sin();
        Ok(40. + 180. * (-((p[0] - ridge_x) / 220.).powi(2)).exp())
    };
    let mut input = city.inputs();
    input.height = &ridge;
    let s = &input.settlements.centers[0];
    let west_id = child(s.id, "west ward");
    let east_id = child(s.id, "east ward");
    let c = ProgramControls {
        catchment_m: Some(3400.),
        districts: [(west_id, [1000., 2000.]), (east_id, [3000., 2000.])]
            .into_iter()
            .map(|(id, center)| DistrictRequest {
                id,
                settlement: s.id,
                center,
                name: None,
                role: Some(EconomicRole::Market),
                social: Some(SocialCharacter::Tenements),
            })
            .collect(),
        ..Default::default()
    };
    let program = CityProgram::generate(&input, 11, &c).unwrap();
    let open = LayoutControls {
        enclosure: 0.,
        park_scale: 0.,
        ..Default::default()
    };
    let layout = run_layout(&input, &program, 11, &open).unwrap();
    let west = layout.districts.iter().find(|d| d.id == west_id).unwrap();
    let east = layout.districts.iter().find(|d| d.id == east_id).unwrap();
    // Ridge bends east to x≈2460 at y=3200 -> west district claims past the x=2000 bisector.
    assert!(
        city.k
            .relation(&west.geometry, &point([2250., 3200.]), Predicate::Covers)
            .unwrap(),
        "west district should follow ridge east at y=3200"
    );
    // Ridge bends west to x≈1540 at y=800 -> east district claims past the x=2000 bisector.
    assert!(
        city.k
            .relation(&east.geometry, &point([1750., 800.]), Predicate::Covers)
            .unwrap(),
        "east district should follow ridge west at y=800"
    );
    assert!(
        city.k
            .intersection_areas(&west.geometry, std::slice::from_ref(&east.geometry))
            .unwrap()[0]
            < 0.1
    );
}

#[test]
fn below_city_threshold_settlements_skip_city_districts_unless_pinned() {
    use crate::civilization::{Order, CITY_MAP_MIN_POPULATION};
    let mut city = City::new();
    let hamlet_id = Id::from_name("marenabotn");
    let town_id = Id::from_name("belmonteberg");
    let hamlet = Settlement {
        order: Order::Village,
        census: Some(300),
        reach_m: 1_200.,
        ..Settlement::new(
            hamlet_id,
            [1000., 1000.],
            rectangle(Bounds(800., 800., 1200., 1200.)),
        )
    };
    let small_town = Settlement {
        order: Order::MarketTown,
        census: Some(3_150),
        reach_m: 2_500.,
        ..Settlement::new(
            town_id,
            [3000., 3000.],
            rectangle(Bounds(2400., 2400., 3600., 3600.)),
        )
    };
    assert!(!hamlet.warrants_city_map());
    assert!(!small_town.warrants_city_map());
    city.settlements = Settlements::of(vec![hamlet, small_town]);
    let input = city.inputs();
    let program = CityProgram::generate(&input, 5, &ProgramControls::default()).unwrap();
    assert!(
        program.districts.is_empty(),
        "below-threshold hamlet/town must skip CityProgram districts, got {}",
        program.districts.len()
    );

    // Reaching CITY_MAP_MIN_POPULATION qualifies for City districts.
    city.settlements.centers[1].order = Order::City;
    city.settlements.centers[1].census = Some(CITY_MAP_MIN_POPULATION);
    assert!(city.settlements.centers[1].warrants_city_map());
    let input = city.inputs();
    let program = CityProgram::generate(&input, 5, &ProgramControls::default()).unwrap();
    assert!(
        !program.districts.is_empty() && program.districts.iter().all(|d| d.settlement == town_id),
        "only the city-order settlement should produce districts"
    );
}

fn test_folk(
    id: Id,
    gov: crate::civilization::Governance,
    craft: Option<crate::crafts::Craft>,
) -> crate::civilization::Folk {
    use crate::civilization::ancestries::Ancestry;
    use crate::civilization::{Building, Folk, FolkRank, Kinship, Pattern, Practice, Rite, Ways};
    use crate::languages::Voice;
    Folk {
        id,
        parent: None,
        rank: FolkRank::People,
        family: Id::from_name("test family"),
        ancestry: Ancestry::Human,
        origin: [2000., 2000.],
        voice: Voice::simple(crate::languages::BaseVoice::Fjords, 1),
        ways: Ways {
            livings: [0.6, 0.2, 0.1, 0.05, 0.05],
            pattern: Pattern::Urban,
            urbanism: 0.8,
            governance: gov,
            kinship: Kinship::Guild,
            building: Building::Stone,
            rite: Rite::Burial,
            crafts: craft
                .into_iter()
                .map(|c| Practice {
                    craft: c,
                    depth: 0.9,
                })
                .collect(),
            terraces: false,
            irrigation: false,
            seafaring: 0.5,
        },
        focus: None,
        name: Some("Test Folk".into()),
        branch: None,
        folk_kind: None,
        openness: 0.6,
        blended_from: vec![],
        cause: None,
        cause_id: None,
    }
}

#[test]
fn civic_order_follows_cultural_governance_and_is_orthogonal_to_economic_role() {
    use crate::civilization::Governance;
    let merchant_folk = Id::from_name("merchant folk");
    let temple_folk = Id::from_name("temple folk");

    let mut merchant_city = City::new();
    merchant_city
        .cultures
        .folk
        .push(test_folk(merchant_folk, Governance::Merchants, None));
    merchant_city.settlements.centers[0].community.peoples = vec![(merchant_folk, 1.0)];

    let mut temple_city = City::new();
    temple_city
        .cultures
        .folk
        .push(test_folk(temple_folk, Governance::Temple, None));
    temple_city.settlements.centers[0].community.peoples = vec![(temple_folk, 1.0)];

    let count_order = |c: &City, wanted: CivicOrder| -> usize {
        (1..=30)
            .filter(|&seed| {
                CityProgram::generate(&c.inputs(), seed, &ProgramControls::default())
                    .unwrap()
                    .charters[0]
                    .civic_order
                    == wanted
            })
            .count()
    };
    let merchant_councils = count_order(&merchant_city, CivicOrder::MerchantCouncil);
    let merchant_theocracies = count_order(&merchant_city, CivicOrder::Theocracy);
    let temple_theocracies = count_order(&temple_city, CivicOrder::Theocracy);
    let temple_merchants = count_order(&temple_city, CivicOrder::MerchantCouncil);
    // The charter carries a city's governance traditions into its civic order; how strongly
    // each tradition pulls is proven on the catalogue draw itself in
    // `civic_order_follows_tradition_role_and_chronicle`.
    assert!(
        merchant_councils > temple_merchants,
        "merchant governance should favour MerchantCouncil: merchant={merchant_councils}/30, temple={temple_merchants}/30"
    );
    assert!(
        temple_theocracies > merchant_theocracies,
        "temple governance should favour Theocracy: temple={temple_theocracies}/30, merchant={merchant_theocracies}/30"
    );

    // Author-locked CivicOrder shifts OrderPosture and SocialCharacter orthogonally without
    // forcing a single EconomicRole.
    let city = City::new();
    let autocracy = CityProgram::generate(
        &city.inputs(),
        42,
        &ProgramControls {
            civic_order: Some(CivicOrder::Autocracy),
            ..Default::default()
        },
    )
    .unwrap();
    let freehold = CityProgram::generate(
        &city.inputs(),
        42,
        &ProgramControls {
            civic_order: Some(CivicOrder::Freehold),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        autocracy.charters[0].posture.fortification
            > freehold.charters[0].posture.fortification + 0.3
    );
    assert!(
        autocracy.charters[0].posture.standing_segregation
            > freehold.charters[0].posture.standing_segregation + 0.4
    );
    let auto_roles: Vec<_> = autocracy.districts.iter().map(|d| d.role).collect();
    let free_roles: Vec<_> = freehold.districts.iter().map(|d| d.role).collect();
    assert_eq!(
        auto_roles, free_roles,
        "EconomicRole draws must remain orthogonal to CivicOrder"
    );
}

#[test]
fn all_seven_magic_crafts_wildlife_and_ruins_activate_district_traits_and_city_craft() {
    use crate::civilization::{Governance, Livelihood, OpportunityKind, Place, PlaceKind, Trade};
    use crate::crafts::Craft;
    use crate::ecology::{RangeKind, WildRange, Wildlife};

    let mut city = City::new();
    let s_id = city.settlements.centers[0].id;
    let fire_folk = Id::from_name("hearth folk");
    city.cultures
        .folk
        .push(test_folk(fire_folk, Governance::Council, Some(Craft::Fire)));
    city.settlements.centers[0].community.peoples = vec![(fire_folk, 1.0)];

    let fire_opp_id = Id::from_name("opp fire");
    city.economy.livelihoods.push(Livelihood {
        settlement: s_id,
        center: [2000., 2000.],
        trade: Trade::Craft,
        secondary: Trade::Ore,
        prosperity: 0.75,
        practices: vec![(OpportunityKind::Fire, fire_opp_id)],
        exports: vec![],
        imports: vec![],
        transit: 0.2,
    });

    let opps = vec![
        Opportunity {
            id: fire_opp_id,
            geometry: point([2000., 2000.]),
            kind: OpportunityKind::Fire,
            strength: 1.0,
        },
        Opportunity {
            id: Id::from_name("opp aurora"),
            geometry: point([2000., 2000.]),
            kind: OpportunityKind::Aurora,
            strength: 1.0,
        },
        Opportunity {
            id: Id::from_name("opp pressure"),
            geometry: point([2000., 2000.]),
            kind: OpportunityKind::Pressure,
            strength: 1.0,
        },
        Opportunity {
            id: Id::from_name("opp salt"),
            geometry: point([2000., 2000.]),
            kind: OpportunityKind::Salt,
            strength: 1.0,
        },
        Opportunity {
            id: Id::from_name("opp greenwood"),
            geometry: point([2000., 2000.]),
            kind: OpportunityKind::Greenwood,
            strength: 1.0,
        },
        Opportunity {
            id: Id::from_name("opp veil"),
            geometry: point([2000., 2000.]),
            kind: OpportunityKind::Veil,
            strength: 1.0,
        },
        Opportunity {
            id: Id::from_name("opp hallowed"),
            geometry: point([2000., 2000.]),
            kind: OpportunityKind::Hallowed,
            strength: 1.0,
        },
        Opportunity {
            id: Id::from_name("opp spring"),
            geometry: point([2000., 2000.]),
            kind: OpportunityKind::Spring,
            strength: 1.0,
        },
    ];
    city.places.sites.push(Place {
        id: Id::from_name("old ruins"),
        kind: PlaceKind::Ruin,
        center: [2050., 2050.],
        geometry: rectangle(Bounds(1950., 1950., 2150., 2150.)),
        sponsor: Id::NIL,
        settlement: Id::NIL,
        purpose: "fallen tower".into(),
        archetype: None,
        evidence: vec![],
        access: None,
        condition: 0.2,
        name: Some("Sunken Spire".into()),
    });
    let wildlife = Wildlife {
        ranges: vec![WildRange {
            id: Id::from_name("cliff rookery"),
            species: Id::from_name("gryphon"),
            kind: RangeKind::Colony,
            geometry: rectangle(Bounds(1900., 1900., 2100., 2100.)),
            abundance: 0.9,
            prey: vec![],
        }],
        ..Default::default()
    };

    let mut input = city.inputs();
    input.opportunities = &opps;
    input.wildlife = Some(&wildlife);
    let c = ProgramControls {
        trait_prevalence: 1.0,
        diversity: 0.0,
        districts: vec![DistrictRequest {
            id: Id::from_name("evidence ward"),
            settlement: s_id,
            center: [2000., 2000.],
            name: None,
            role: None,
            social: None,
        }],
        ..Default::default()
    };
    let program = CityProgram::generate(&input, 9, &c).unwrap();
    let core = &program.districts[0];
    let active: Vec<DistrictTrait> = core.traits.iter().map(|t| t.kind).collect();
    for expected in [
        DistrictTrait::FireHearth,
        DistrictTrait::AuroraSpire,
        DistrictTrait::PressureVault,
        DistrictTrait::Ossuary,
        DistrictTrait::Greenwood,
        DistrictTrait::Veil,
        DistrictTrait::HallowedGround,
        DistrictTrait::Spring,
        DistrictTrait::Rookery,
        DistrictTrait::Ruins,
    ] {
        assert!(
            active.contains(&expected),
            "expected {:?} to activate on core district with direct evidence; got {:?}",
            expected,
            active
        );
    }

    // Fire economy + Fire folk + local Fire medium should strongly elect CityCraft::Fire.
    let fire_only = [opps[0].clone()];
    let mut fire_input = city.inputs();
    fire_input.opportunities = &fire_only;
    let mut fire_cities = 0;
    for seed in 1..=20 {
        let p = CityProgram::generate(&fire_input, seed, &ProgramControls::default()).unwrap();
        if p.charters[0]
            .practised_craft
            .as_ref()
            .is_some_and(|cc| cc.craft == Craft::Fire)
        {
            fire_cities += 1;
        }
    }
    assert!(
        fire_cities >= 12,
        "strong Fire economy/culture/medium should adopt Fire craft often, got {fire_cities}/20"
    );

    // Mundane city with no opportunities/crafts stays None.
    let plain = City::new();
    let p_plain = CityProgram::generate(&plain.inputs(), 9, &ProgramControls::default()).unwrap();
    assert!(p_plain.charters[0].practised_craft.is_none());
}

#[test]
fn physical_catchment_scales_monotonically_across_city_sizes_and_scale_control() {
    let run_city = |span: f64, pop: u64, scale: f64| -> (f64, usize) {
        let mut city = City::new();
        city.frame = rectangle(Bounds(-500., -500., span + 500., span + 500.));
        city.settlements.centers[0] = Settlement {
            reach_m: span * 2.,
            development: 0.8,
            census: Some(pop),
            ..Settlement::new(
                city.settlements.centers[0].id,
                [span * 0.5, span * 0.5],
                rectangle(Bounds(0., 0., span, span)),
            )
        };
        let p = CityProgram::generate(
            &city.inputs(),
            17,
            &ProgramControls {
                catchment_scale: scale,
                ..Default::default()
            },
        )
        .unwrap();
        (p.districts[0].catchment_m, p.districts.len())
    };
    let (r_small, n_small) = run_city(2_200., 30_000, 1.0);
    let (r_med, n_med) = run_city(4_000., 180_000, 1.0);
    let (r_large, n_large) = run_city(7_500., 500_000, 1.0);
    assert!(
        r_small < r_med && r_med < r_large,
        "ward reach must scale monotonically with city size: {r_small} < {r_med} < {r_large}"
    );
    assert!(
        n_small < n_med && n_med < n_large,
        "district count must grow monotonically with city size: {n_small} < {n_med} < {n_large}"
    );
    assert!(
        (3..=6).contains(&n_small) && (6..=10).contains(&n_med) && (8..=13).contains(&n_large),
        "unexpected counts: small={n_small}, med={n_med}, large={n_large}"
    );

    let (_, n_broad) = run_city(4_000., 180_000, 0.6);
    let (_, n_dense) = run_city(4_000., 180_000, 1.8);
    assert!(
        n_dense > n_broad * 2,
        "catchment_scale must monotonically pack more wards: broad={n_broad}, dense={n_dense}"
    );
}

#[test]
fn regional_places_classify_into_city_scale_works_hotspots_and_excluded_outskirts_with_harbor_snapping(
) {
    use crate::civilization::{Place, PlaceKind};
    let mut city = City::new();
    let s_id = city.settlements.centers[0].id;
    let palace_id = Id::from_name("world palace");
    let market_id = Id::from_name("world market hall");
    let quarry_id = Id::from_name("world quarry");
    let harbor_id = Id::from_name("edge harbor");

    // 2 km² world-scale polygon that used to wipe out city interiors!
    let giant_blob = rectangle(Bounds(1000., 1000., 2400., 2400.));
    city.places.sites.extend([
        Place {
            id: palace_id,
            kind: PlaceKind::Palace,
            center: [1700., 1700.],
            geometry: giant_blob.clone(),
            sponsor: s_id,
            settlement: s_id,
            purpose: "royal seat".into(),
            archetype: None,
            evidence: vec![],
            access: None,
            condition: 0.9,
            name: Some("Highkeep".into()),
        },
        Place {
            id: market_id,
            kind: PlaceKind::MarketHall,
            center: [2300., 2100.],
            geometry: giant_blob.clone(),
            sponsor: s_id,
            settlement: s_id,
            purpose: "cloth trade".into(),
            archetype: None,
            evidence: vec![],
            access: None,
            condition: 0.9,
            name: Some("Cloth Hall".into()),
        },
        Place {
            id: quarry_id,
            kind: PlaceKind::Quarry,
            center: [3400., 3400.],
            geometry: rectangle(Bounds(3200., 3200., 3600., 3600.)),
            sponsor: s_id,
            settlement: s_id,
            purpose: "limestone".into(),
            archetype: None,
            evidence: vec![],
            access: None,
            condition: 0.8,
            name: Some("North Quarry".into()),
        },
        Place {
            id: harbor_id,
            kind: PlaceKind::Harbor,
            // 80 m outside the west edge (x=0) of the dry body — simulating a water-edge anchor.
            center: [-80., 2000.],
            geometry: rectangle(Bounds(-200., 1800., 50., 2200.)),
            sponsor: s_id,
            settlement: s_id,
            purpose: "sea port".into(),
            archetype: None,
            evidence: vec![],
            access: None,
            condition: 0.9,
            name: Some("Old Quay".into()),
        },
    ]);

    let input = city.inputs();
    let program = CityProgram::generate(&input, 13, &ProgramControls::default()).unwrap();
    let layout = run_layout(&input, &program, 13, &LayoutControls::default()).unwrap();

    // 1. Palace -> city-scale MajorWork, NOT 2 km² blob in layout!
    let palace_dest = program
        .destinations
        .iter()
        .find(|d| d.source == Some(palace_id))
        .expect("Palace should be preserved");
    assert_eq!(palace_dest.kind, DestinationKind::MajorWork);
    assert!(
        palace_dest.area_m2 <= 60_000.,
        "Palace area_m2 must be city-scale, got {}",
        palace_dest.area_m2
    );
    let palace_work = layout
        .works
        .iter()
        .find(|w| w.id == palace_dest.id)
        .expect("MajorWork should reserve city-scale footprint in layout");
    let reserved_area = city.k.area(&palace_work.geometry).unwrap();
    assert!(
        (4_000. ..=65_000.).contains(&reserved_area),
        "Palace layout reservation must be city-scale (not 2 km² world blob), got {reserved_area}"
    );

    // 2. MarketHall -> Hotspot (no WorkKind::Reservation void carved in layout!).
    let market_dest = program
        .destinations
        .iter()
        .find(|d| d.source == Some(market_id))
        .expect("MarketHall should be preserved as Hotspot");
    assert_eq!(market_dest.kind, DestinationKind::Hotspot);
    assert!(
        layout.works.iter().all(|w| w.id != market_dest.id),
        "Hotspot must not carve a CityWork reservation void in layout"
    );

    // 3. Quarry (Outskirt) -> excluded from city destinations.
    assert!(
        program
            .destinations
            .iter()
            .all(|d| d.source != Some(quarry_id)),
        "Outskirt PlaceKind::Quarry must be excluded from city destinations"
    );

    // 4. Water-edge Harbor -> snapped onto dry bank and preserved as MajorWork!
    let harbor_dest = program
        .destinations
        .iter()
        .find(|d| d.source == Some(harbor_id))
        .expect("Water-edge Harbor within 250 m must snap onto dry bank");
    assert_eq!(harbor_dest.kind, DestinationKind::MajorWork);
    assert!(
        harbor_dest.center[0] >= 0.,
        "Snapped harbor center must lie on dry ground, got {:?}",
        harbor_dest.center
    );
}

#[test]
fn major_work_count_scales_with_population_and_deduplicates_inherited_works() {
    use crate::civilization::{Place, PlaceKind};

    let count_works = |span: f64, pop: u64, seed: u64| -> usize {
        let mut city = City::new();
        city.frame = rectangle(Bounds(-500., -500., span + 500., span + 500.));
        city.settlements.centers[0] = Settlement {
            reach_m: span * 2.,
            development: 0.8,
            census: Some(pop),
            ..Settlement::new(
                city.settlements.centers[0].id,
                [span * 0.5, span * 0.5],
                rectangle(Bounds(0., 0., span, span)),
            )
        };
        let p = CityProgram::generate(&city.inputs(), seed, &ProgramControls::default()).unwrap();
        p.destinations
            .iter()
            .filter(|d| d.kind == DestinationKind::MajorWork)
            .count()
    };

    let small_total: usize = (1..=12).map(|s| count_works(2_200., 35_000, s)).sum();
    let metro_total: usize = (1..=12).map(|s| count_works(7_500., 600_000, s)).sum();
    assert!(
        metro_total > small_total * 2,
        "metropolis must generate strictly more major works than a small city: small={small_total}, metro={metro_total}"
    );

    // Inherited Palace counts toward the band and prevents duplicate grand-palace.
    let mut city = City::new();
    let s_id = city.settlements.centers[0].id;
    city.settlements.centers[0].census = Some(60_000);
    city.places.sites.push(Place {
        id: Id::from_name("inherited palace"),
        kind: PlaceKind::Palace,
        center: [2000., 2000.],
        geometry: rectangle(Bounds(1950., 1950., 2050., 2050.)),
        sponsor: s_id,
        settlement: s_id,
        purpose: "seat".into(),
        archetype: None,
        evidence: vec![],
        access: None,
        condition: 0.9,
        name: Some("Old Palace".into()),
    });
    let p = CityProgram::generate(&city.inputs(), 7, &ProgramControls::default()).unwrap();
    let works: Vec<_> = p
        .destinations
        .iter()
        .filter(|d| d.kind == DestinationKind::MajorWork)
        .collect();
    assert_eq!(
        works.len(),
        1,
        "inherited Palace satisfies the 60k band (expected 1.0) without adding a redundant work"
    );
    assert!(works.iter().all(|w| w.label != "grand-palace"));
    let hotspots: Vec<_> = p
        .destinations
        .iter()
        .filter(|d| d.kind == DestinationKind::Hotspot)
        .collect();
    assert!(
        hotspots.len() >= p.districts.len(),
        "every district should receive at least one hotspot POI"
    );
}

fn isoperimetric_quotient(k: &NativeGeos, g: &Geometry) -> f64 {
    let area = k.area(g).unwrap();
    let perim = k.boundary(g).unwrap().map_or(0., |b| k.length(&b).unwrap());
    if perim <= 1e-6 {
        return 0.;
    }
    4. * std::f64::consts::PI * area / (perim * perim)
}

#[test]
fn organic_body_stretches_along_incoming_highways_and_avoids_steep_hills_and_neighbors() {
    let mut city = City::new();
    city.frame = rectangle(Bounds(-1500., -1500., 5500., 5500.));
    let main_id = city.settlements.centers[0].id;
    city.settlements.centers[0].envelope = rectangle(Bounds(400., 400., 3600., 3600.));
    // Add an independent neighboring settlement east of the city.
    let neighbor_id = Id::from_name("east hamlet");
    let neighbor_env = rectangle(Bounds(4100., 1600., 4900., 2400.));
    city.settlements.centers.push(Settlement {
        reach_m: 1500.,
        development: 0.4,
        census: Some(1_200),
        ..Settlement::new(neighbor_id, [4500., 2000.], neighbor_env.clone())
    });
    // Incoming regional highway from the west.
    city.ways.segments = vec![Way {
        id: Id::from_name("west trunk highway"),
        from: main_id,
        to: Id::NIL,
        geometry: line(&[[-1400., 2000.], [1950., 2000.]]),
        mode: Passage::Road,
        use_weight: 4.,
        crossings: vec![],
        causes: vec![],
    }];
    // Steep escarpment rising north of y = 2500.
    let escarpment = |p: Point| {
        let rise = (p[1] - 2500.).max(0.);
        Ok(40. + 0.0022 * rise * rise)
    };
    let mut input = city.inputs();
    input.height = &escarpment;
    let program = CityProgram::generate(&input, 23, &ProgramControls::default()).unwrap();
    let layout = run_layout(&input, &program, 23, &LayoutControls::default()).unwrap();
    let body = layout.bodies.get(&main_id).expect("city body must exist");
    let bounds = city.k.bounds(body).unwrap();
    let body_area = city.k.area(body).unwrap();
    let frame_area = city.k.area(&city.frame).unwrap();

    // Organic non-circular shape leaving open countryside inside the map frame.
    let iq = isoperimetric_quotient(&city.k, body);
    assert!(
        iq < 0.90,
        "city body should be non-circular (isoperimetric quotient={iq:.3})"
    );
    assert!(
        body_area < frame_area * 0.55,
        "city body must leave surrounding countryside open: body={body_area:.0}, frame={frame_area:.0}"
    );
    // Stretches farther along the west highway corridor than up the steep north escarpment.
    let west_reach = 2000. - bounds.0;
    let north_reach = bounds.3 - 2000.;
    assert!(
        west_reach > north_reach * 1.25,
        "body should stretch along west highway ({west_reach:.0} m) and pull back from steep north hill ({north_reach:.0} m)"
    );
    // Preserves neighboring independent settlement.
    let overlap = city
        .k
        .intersection_areas(body, std::slice::from_ref(&neighbor_env))
        .unwrap()[0];
    assert!(
        overlap < 1.0,
        "city body must not swallow neighboring independent settlement (overlap={overlap:.1} m^2)"
    );
}

#[test]
fn walked_walls_adapt_to_water_and_posture_and_raise_enclosed_density() {
    let make_city = || {
        let mut city = City::new();
        city.frame = rectangle(Bounds(-1000., -1000., 5000., 5000.));
        city.settlements.centers[0].census = Some(140_000);
        let main_id = city.settlements.centers[0].id;
        city.ways.segments = vec![
            Way {
                id: Id::from_name("west road"),
                from: main_id,
                to: Id::NIL,
                geometry: line(&[[-900., 2000.], [1950., 2000.]]),
                mode: Passage::Road,
                use_weight: 3.,
                crossings: vec![],
                causes: vec![],
            },
            Way {
                id: Id::from_name("south road"),
                from: main_id,
                to: Id::NIL,
                geometry: line(&[[2000., -900.], [2000., 1950.]]),
                mode: Passage::Road,
                use_weight: 2.5,
                crossings: vec![],
                causes: vec![],
            },
        ];
        city
    };

    // Case A: Fortified inland city builds walked multi-stretch walls with gates and raises core density.
    let city = make_city();
    let input = city.inputs();
    let program = CityProgram::generate(
        &input,
        31,
        &ProgramControls {
            civic_order: Some(CivicOrder::Autocracy),
            ..Default::default()
        },
    )
    .unwrap();
    let walled = run_layout(
        &input,
        &program,
        31,
        &LayoutControls {
            enclosure: 0.82,
            ..Default::default()
        },
    )
    .unwrap();
    let unwalled = run_layout(
        &input,
        &program,
        31,
        &LayoutControls {
            enclosure: 0.,
            ..Default::default()
        },
    )
    .unwrap();

    let walls: Vec<_> = walled
        .works
        .iter()
        .filter(|w| w.kind == WorkKind::Wall)
        .collect();
    let gates: Vec<_> = walled
        .works
        .iter()
        .filter(|w| w.kind == WorkKind::Gate)
        .collect();
    assert!(!walls.is_empty(), "fortified city must walk standing walls");
    assert!(
        !gates.is_empty(),
        "standing walls crossed by principal ways must open gates"
    );
    for w in &walls {
        assert!(
            matches!(w.geometry, Geometry::LineString { .. }),
            "each wall stretch must be a LineString for tight ADR 0026 bounds"
        );
        assert!(
            city.k.length(&w.geometry).unwrap() > 20.,
            "wall stretch must not be a degenerate micro-stub"
        );
    }
    assert!(
        unwalled
            .works
            .iter()
            .all(|w| !matches!(w.kind, WorkKind::Wall | WorkKind::Gate)),
        "enclosure = 0 must produce zero walls and gates"
    );

    let core_density = |layout: &CityLayout| -> f64 {
        let core: Vec<f64> = layout
            .tracts
            .iter()
            .filter_map(|t| {
                let p = xy(city.k.interior_position(&t.geometry).unwrap());
                (distance(p, [2000., 2000.]) < 1100.).then_some(t.demand.density)
            })
            .collect();
        core.iter().sum::<f64>() / core.len().max(1) as f64
    };
    let outskirt_density = |layout: &CityLayout| -> f64 {
        let outer: Vec<f64> = layout
            .tracts
            .iter()
            .filter_map(|t| {
                let p = xy(city.k.interior_position(&t.geometry).unwrap());
                (distance(p, [2000., 2000.]) > 1900.).then_some(t.demand.density)
            })
            .collect();
        outer.iter().sum::<f64>() / outer.len().max(1) as f64
    };
    assert!(
        core_density(&walled) > core_density(&unwalled) * 1.08,
        "standing walls must boost enclosed core density: walled={:.3}, unwalled={:.3}",
        core_density(&walled),
        core_density(&unwalled)
    );
    // Core and outskirts hold differently drawn districts, so only the direction is general;
    // the walls' own boost is the walled-against-unwalled comparison above.
    assert!(
        core_density(&walled) > outskirt_density(&walled),
        "walled core tracts must be denser than unwalled outer tracts: core={:.3}, outskirts={:.3}",
        core_density(&walled),
        outskirt_density(&walled)
    );

    // Case B: Coastal city (open sea east of x = 2700) keeps walked walls on dry land.
    assert_coastal_walls_stay_dry(make_city());
}

fn assert_coastal_walls_stay_dry(coastal: City) {
    let sea_height = |p: Point| Ok(if p[0] > 2700. { -12. } else { 32. });
    let mut coastal_in = coastal.inputs();
    coastal_in.height = &sea_height;
    let coastal_prog = CityProgram::generate(
        &coastal_in,
        37,
        &ProgramControls {
            civic_order: Some(CivicOrder::Autocracy),
            ..Default::default()
        },
    )
    .unwrap();
    let coastal_layout = run_layout(
        &coastal_in,
        &coastal_prog,
        37,
        &LayoutControls {
            enclosure: 0.85,
            ..Default::default()
        },
    )
    .unwrap();
    let sea_walls: Vec<_> = coastal_layout
        .works
        .iter()
        .filter(|w| w.kind == WorkKind::Wall)
        .collect();
    assert!(
        !sea_walls.is_empty(),
        "fortified port should walk landward walls"
    );
    for w in &sea_walls {
        for path in crate::spatial::trace_paths(&w.geometry) {
            for pt in path {
                assert!(
                    xy(pt)[0] <= 2720.,
                    "walked coastal wall must not march into open sea: x={:.1}",
                    xy(pt)[0]
                );
            }
        }
    }
}

#[test]
fn parks_and_major_work_compounds_are_non_circular_and_city_scaled() {
    use crate::civilization::{Place, PlaceKind};

    let mut city = City::new();
    let s_id = city.settlements.centers[0].id;
    city.settlements.centers[0].census = Some(260_000);
    for (name, kind, center) in [
        ("royal palace", PlaceKind::Palace, [1850., 2050.]),
        ("high fortress", PlaceKind::Fortress, [2350., 2350.]),
        ("grand temple", PlaceKind::Temple, [1600., 1650.]),
        ("south wharf", PlaceKind::Harbor, [2450., 1650.]),
    ] {
        city.places.sites.push(Place {
            id: Id::from_name(name),
            kind,
            center,
            geometry: rectangle(Bounds(
                center[0] - 80.,
                center[1] - 80.,
                center[0] + 80.,
                center[1] + 80.,
            )),
            sponsor: s_id,
            settlement: s_id,
            purpose: name.into(),
            archetype: None,
            evidence: vec![],
            access: None,
            condition: 0.9,
            name: Some(name.into()),
        });
    }

    let input = city.inputs();
    let program = CityProgram::generate(&input, 41, &ProgramControls::default()).unwrap();
    let layout = run_layout(&input, &program, 41, &LayoutControls::default()).unwrap();
    let body_area = city.k.area(layout.bodies.get(&s_id).unwrap()).unwrap();

    let parks: Vec<_> = layout
        .works
        .iter()
        .filter(|w| w.kind == WorkKind::Park)
        .collect();
    let reserves: Vec<_> = layout
        .works
        .iter()
        .filter(|w| w.kind == WorkKind::Reservation)
        .collect();
    assert!(
        !parks.is_empty(),
        "city must reserve at least one organic park"
    );
    assert!(
        reserves.len() >= 3,
        "city must reserve compounds for inherited major works, got {}",
        reserves.len()
    );

    for park in &parks {
        let iq = isoperimetric_quotient(&city.k, &park.geometry);
        assert!(
            iq < 0.92,
            "park must be non-circular organic polygon (isoperimetric quotient={iq:.3})"
        );
    }
    for res in &reserves {
        let iq = isoperimetric_quotient(&city.k, &res.geometry);
        let area = city.k.area(&res.geometry).unwrap();
        assert!(
            iq < 0.92,
            "major-work compound must be non-circular (isoperimetric quotient={iq:.3})"
        );
        assert!(
            area <= body_area * MAX_WORK_BODY_SHARE * 1.25,
            "major-work compound must remain city-scaled: area={area:.0}, body={body_area:.0}"
        );
    }
}

#[test]
fn principal_ways_curve_with_planned_order_and_retain_countryside_approaches() {
    let run_with_order = |order: CivicOrder, seed: u64| {
        let mut city = City::new();
        city.frame = rectangle(Bounds(-3500., -3500., 7500., 7500.));
        let main_id = city.settlements.centers[0].id;
        city.ways.segments = vec![
            Way {
                id: Id::from_name("west approach"),
                from: main_id,
                to: Id::NIL,
                geometry: line(&[[-3400., 2000.], [1900., 2000.]]),
                mode: Passage::Road,
                use_weight: 3.,
                crossings: vec![],
                causes: vec![],
            },
            Way {
                id: Id::from_name("east approach"),
                from: main_id,
                to: Id::NIL,
                geometry: line(&[[7400., 2000.], [2100., 2000.]]),
                mode: Passage::Road,
                use_weight: 3.,
                crossings: vec![],
                causes: vec![],
            },
        ];
        let input = city.inputs();
        let program = CityProgram::generate(
            &input,
            seed,
            &ProgramControls {
                civic_order: Some(order),
                ..Default::default()
            },
        )
        .unwrap();
        let layout = run_layout(&input, &program, seed, &LayoutControls::default()).unwrap();
        (city, layout)
    };

    let mean_sinuosity = |city: &City, layout: &CityLayout| -> (f64, usize) {
        let approach_ids: BTreeSet<Id> = city.ways.segments.iter().map(|w| w.id).collect();
        let mut sum = 0.;
        let mut count = 0usize;
        for w in layout.works.iter().filter(|w| {
            w.kind == WorkKind::PrincipalWay
                && !w.related.iter().any(|id| approach_ids.contains(id))
        }) {
            for path in crate::spatial::trace_paths(&w.geometry) {
                if path.len() < 3 {
                    continue;
                }
                let chord = distance(xy(path[0]), xy(*path.last().unwrap()));
                if chord < 150. {
                    continue;
                }
                let len = city.k.length(&w.geometry).unwrap();
                sum += len / chord;
                count += 1;
            }
        }
        (if count > 0 { sum / count as f64 } else { 1. }, count)
    };

    let (organic_city, organic_layout) = run_with_order(CivicOrder::Freehold, 53);
    let (planned_city, planned_layout) = run_with_order(CivicOrder::Autocracy, 53);

    let (org_sin, org_count) = mean_sinuosity(&organic_city, &organic_layout);
    let (plan_sin, plan_count) = mean_sinuosity(&planned_city, &planned_layout);
    assert!(
        org_count >= 3 && plan_count >= 3,
        "expected multi-vertex curved thoroughfares: organic={org_count}, planned={plan_count}"
    );
    assert!(
        org_sin > 1.008,
        "organic principal ways should curve beyond straight Delaunay chords (sinuosity={org_sin:.4})"
    );
    assert!(
        org_sin > plan_sin + 0.002,
        "organic Freehold thoroughfares should curve more than planned Autocracy thoroughfares: organic={org_sin:.4}, planned={plan_sin:.4}"
    );

    // Retained incoming highways must extend across the surrounding countryside outside `body`.
    let main_id = organic_city.settlements.centers[0].id;
    let body = organic_layout.bodies.get(&main_id).unwrap();
    let outside_len: f64 = organic_layout
        .works
        .iter()
        .filter(|w| w.kind == WorkKind::PrincipalWay && !w.related.is_empty())
        .map(|w| {
            organic_city
                .k
                .overlay(&w.geometry, body, Overlay::Difference)
                .unwrap()
                .map_or(0., |g| organic_city.k.length(&g).unwrap())
        })
        .sum();
    assert!(
        outside_len > 600.,
        "retained highway approaches should remain continuous across surrounding countryside (outside_len={outside_len:.0} m)"
    );
}

#[test]
fn default_wall_distribution_spans_unwalled_partial_single_and_multi_era_cities() {
    use crate::civilization::chronicle::{ChronicleEvent, Era, EventKind};
    use crate::civilization::SettlementRole;

    let mut unwalled = 0usize;
    let mut walled_single_or_partial = 0usize;
    let mut multi_era = 0usize;

    let cases = [
        (CivicOrder::Freehold, SettlementRole::Market, false, 45_000),
        (
            CivicOrder::MerchantCouncil,
            SettlementRole::Port,
            false,
            65_000,
        ),
        (CivicOrder::Democracy, SettlementRole::Market, false, 80_000),
        (
            CivicOrder::PrincelySeat,
            SettlementRole::Market,
            true,
            160_000,
        ),
        (
            CivicOrder::Autocracy,
            SettlementRole::Stronghold,
            true,
            220_000,
        ),
    ];

    for (case_idx, &(order, role, contested, pop)) in cases.iter().enumerate() {
        for rep in 0..5u64 {
            let seed = 100 + case_idx as u64 * 17 + rep * 3;
            let mut city = City::new();
            let s_id = city.settlements.centers[0].id;
            city.settlements.centers[0].role = role;
            city.settlements.centers[0].census = Some(pop);
            if contested {
                city.settlements.centers[0].chronicle.push(ChronicleEvent {
                    era: Era::ContactAndEmpires,
                    years_ago: 200,
                    place: s_id,
                    kind: EventKind::Conquered {
                        by_realm: Id::from_name("empire"),
                        substrate_people: None,
                    },
                    summary: "conquered".into(),
                });
            }
            let input = city.inputs();
            let prog = CityProgram::generate(
                &input,
                seed,
                &ProgramControls {
                    civic_order: Some(order),
                    ..Default::default()
                },
            )
            .unwrap();
            let layout = run_layout(&input, &prog, seed, &LayoutControls::default()).unwrap();
            let wall_works: Vec<_> = layout
                .works
                .iter()
                .filter(|w| w.kind == WorkKind::Wall)
                .collect();
            if wall_works.is_empty() {
                unwalled += 1;
            } else {
                let s_id = city.settlements.centers[0].id;
                let inner_prefix = child(s_id, "inner enclosure");
                let has_inner = wall_works
                    .iter()
                    .any(|w| (0..12).any(|i| w.id == child(inner_prefix, &format!("stretch {i}"))));
                if has_inner {
                    multi_era += 1;
                } else {
                    walled_single_or_partial += 1;
                }
            }
        }
    }

    assert!(
        unwalled >= 4,
        "expected peaceful freeholds/ports to regularly be unwalled: unwalled={unwalled}, single/partial={walled_single_or_partial}, multi={multi_era}"
    );
    assert!(
        walled_single_or_partial >= 3,
        "expected single/partial walled cities across default seeds: unwalled={unwalled}, single/partial={walled_single_or_partial}, multi={multi_era}"
    );
    assert!(
        multi_era >= 2,
        "expected fortified/contested capitals to produce multi-era walls: unwalled={unwalled}, single/partial={walled_single_or_partial}, multi={multi_era}"
    );
}

#[test]
fn incoming_approaches_curve_and_collectors_densify_city_network() {
    let mut city = City::new();
    city.frame = rectangle(Bounds(-3000., -3000., 7000., 7000.));
    let main_id = city.settlements.centers[0].id;
    city.ways.segments = vec![
        Way {
            id: Id::from_name("west regional"),
            from: main_id,
            to: Id::NIL,
            geometry: line(&[[-3000., 2000.], [1950., 2000.]]),
            mode: Passage::Road,
            use_weight: 3.5,
            crossings: vec![],
            causes: vec![],
        },
        Way {
            id: Id::from_name("east regional"),
            from: main_id,
            to: Id::NIL,
            geometry: line(&[[7000., 2000.], [2050., 2000.]]),
            mode: Passage::Road,
            use_weight: 3.5,
            crossings: vec![],
            causes: vec![],
        },
    ];
    let input = city.inputs();
    let program = CityProgram::generate(&input, 61, &ProgramControls::default()).unwrap();
    let dense = run_layout(&input, &program, 61, &LayoutControls::default()).unwrap();
    let tree_only = run_layout(
        &input,
        &program,
        61,
        &LayoutControls {
            road_density: 0.0,
            ..Default::default()
        },
    )
    .unwrap();

    let approach_ids: BTreeSet<Id> = city.ways.segments.iter().map(|w| w.id).collect();
    let approaches: Vec<_> = dense
        .works
        .iter()
        .filter(|w| {
            w.kind == WorkKind::PrincipalWay && w.related.iter().any(|id| approach_ids.contains(id))
        })
        .collect();
    assert!(
        approaches.len() >= 2,
        "expected both regional highway approaches"
    );
    for road in &approaches {
        let path = &crate::spatial::trace_paths(&road.geometry)[0];
        assert!(
            path.len() >= 6,
            "inherited regional approach must be resampled, not a 2-point straight chord (verts={})",
            path.len()
        );
        let chord = distance(xy(path[0]), xy(*path.last().unwrap()));
        let len = city.k.length(&road.geometry).unwrap();
        assert!(
            len / chord > 1.003,
            "inherited regional approach should curve gently instead of slicing dead-straight (sinuosity={:.4})",
            len / chord
        );
    }

    let dense_roads = dense
        .works
        .iter()
        .filter(|w| w.kind == WorkKind::PrincipalWay)
        .count();
    let tree_roads = tree_only
        .works
        .iter()
        .filter(|w| w.kind == WorkKind::PrincipalWay)
        .count();
    assert!(
        dense_roads > tree_roads + 4,
        "collector and belt loops should substantially densify city arterials over tree-only baseline: dense={dense_roads}, tree={tree_roads}"
    );
}

#[test]
fn districts_parks_and_body_avoid_bullseye_and_respond_to_geology_ecology_climate() {
    // 1. Founding district is not pinned to geometric center and parks do not swallow s.center.
    let city = City::new();
    let input = city.inputs();
    let mut off_center_first = 0usize;
    for seed in 1..=8u64 {
        let prog = CityProgram::generate(&input, seed, &ProgramControls::default()).unwrap();
        if distance(prog.districts[0].center, [2000., 2000.]) > 120. {
            off_center_first += 1;
        }
        let layout = run_layout(&input, &prog, seed, &LayoutControls::default()).unwrap();
        for park in layout.works.iter().filter(|w| w.kind == WorkKind::Park) {
            assert!(
                !city
                    .k
                    .relation(&park.geometry, &point([2000., 2000.]), Predicate::Covers)
                    .unwrap(),
                "park should not swallow the city center crossroads"
            );
        }
    }
    assert!(
        off_center_first >= 6,
        "founding district should anchor on varied site nuclei rather than hardcoded geometric center ({off_center_first}/8)"
    );

    // 2. Climate & ecology: temperate wooded city wants more green space & parks than arid desert city.
    let temperate_ground = |_: Point| {
        Ok(UrbanGround {
            fertility: 0.85,
            woodland: 0.65,
            mean_temp_c: 15.0,
            aridity: 0.18,
            ..UrbanGround::default()
        })
    };
    let desert_ground = |_: Point| {
        Ok(UrbanGround {
            fertility: 0.12,
            woodland: 0.0,
            mean_temp_c: 34.0,
            aridity: 0.94,
            ..UrbanGround::default()
        })
    };
    let mut temp_green = 0.0;
    let mut desert_green = 0.0;
    let mut temp_park_area = 0.0;
    let mut desert_park_area = 0.0;
    let mut temp_density = 0.0;
    let mut desert_density = 0.0;
    for seed in 10..18u64 {
        let mut t_in = city.inputs();
        t_in.ground = &temperate_ground;
        let tp = CityProgram::generate(&t_in, seed, &ProgramControls::default()).unwrap();
        temp_green += tp.districts.iter().map(|d| d.demand.green).sum::<f64>()
            / tp.districts.len().max(1) as f64;
        temp_density += tp.districts.iter().map(|d| d.demand.density).sum::<f64>()
            / tp.districts.len().max(1) as f64;
        temp_park_area += tp
            .destinations
            .iter()
            .filter(|d| d.is_park())
            .map(|d| d.area_m2)
            .sum::<f64>();

        let mut d_in = city.inputs();
        d_in.ground = &desert_ground;
        let dp = CityProgram::generate(&d_in, seed, &ProgramControls::default()).unwrap();
        desert_green += dp.districts.iter().map(|d| d.demand.green).sum::<f64>()
            / dp.districts.len().max(1) as f64;
        desert_density += dp.districts.iter().map(|d| d.demand.density).sum::<f64>()
            / dp.districts.len().max(1) as f64;
        desert_park_area += dp
            .destinations
            .iter()
            .filter(|d| d.is_park())
            .map(|d| d.area_m2)
            .sum::<f64>();
    }
    assert!(
        temp_green > desert_green * 1.4,
        "temperate wooded city should have stronger green demand than desert: temp={temp_green:.2}, desert={desert_green:.2}"
    );
    assert!(
        temp_park_area > desert_park_area * 1.5,
        "temperate wooded city should reserve more park area than arid desert: temp={temp_park_area:.0}, desert={desert_park_area:.0}"
    );
    assert!(
        desert_density > temp_density,
        "arid desert city should be more compact than temperate city: desert={desert_density:.3}, temp={temp_density:.3}"
    );

    // 3. Ocean coastline & wetland avoidance in organic body growth.
    assert_coastal_and_swamp_body_avoidance();
}

fn assert_coastal_and_swamp_body_avoidance() {
    let mut coastal = City::new();
    coastal.frame = rectangle(Bounds(-1000., -1000., 5000., 5000.));
    coastal.ways.segments.clear();
    let coast_height = |p: Point| Ok(if p[0] > 2600. { -8.0 } else { 25.0 });
    let west_swamp = |p: Point| {
        Ok(UrbanGround {
            wetness: if p[0] < 1200. { 0.90 } else { 0.05 },
            ..UrbanGround::default()
        })
    };
    let mut c_in = coastal.inputs();
    c_in.height = &coast_height;
    c_in.ground = &west_swamp;
    let cp = CityProgram::generate(&c_in, 73, &ProgramControls::default()).unwrap();
    let cl = run_layout(&c_in, &cp, 73, &LayoutControls::default()).unwrap();
    let body = cl.bodies.get(&coastal.settlements.centers[0].id).unwrap();
    let b = coastal.k.bounds(body).unwrap();
    assert!(
        b.2 <= 2680.,
        "city body must stop at ocean coastline x=2600, got max_x={:.1}",
        b.2
    );
    let ns_span = b.3 - b.1;
    let west_reach = 2000. - b.0;
    assert!(
        ns_span * 0.5 > west_reach * 1.1,
        "city body should stretch farther on dry N-S ground ({:.0} m) than into western swamp ({west_reach:.0} m)",
        ns_span * 0.5
    );
}

#[test]
fn parks_sit_inside_city_body_instead_of_glued_to_outer_rim() {
    let city = City::new();
    let input = city.inputs();
    let sid = city.settlements.centers[0].id;
    let mut total_parks = 0usize;
    let mut interior_parks = 0usize;
    for seed in [17, 29, 41, 53, 67, 83] {
        let program = CityProgram::generate(&input, seed, &ProgramControls::default()).unwrap();
        let layout = run_layout(&input, &program, seed, &LayoutControls::default()).unwrap();
        let body = layout.bodies.get(&sid).unwrap();
        let rim = city.k.boundary(body).unwrap().unwrap();
        for park in layout.works.iter().filter(|w| w.kind == WorkKind::Park) {
            total_parks += 1;
            let dist = city.k.distance(&park.geometry, &rim).unwrap();
            if dist > 20.0 {
                interior_parks += 1;
            }
        }
    }
    assert!(
        total_parks >= 6 && interior_parks * 2 >= total_parks,
        "parks should sit inside the city body rather than sheared flat on the outer rim: {interior_parks}/{total_parks} interior"
    );
}
