use super::*;
use crate::civilization::{Passage, Way};
use crate::geography::Owned;
use atlas_gis::geometry::NativeGeos;
use atlas_map::{regions::rectangle, Bounds};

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
        voice: Voice::simple("nordic", 1),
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
    assert!(
        merchant_councils >= 16 && merchant_councils > temple_merchants * 3,
        "merchant governance should strongly favour MerchantCouncil: merchant={merchant_councils}/30, temple={temple_merchants}/30"
    );
    assert!(
        temple_theocracies >= 18 && temple_theocracies > merchant_theocracies * 3,
        "temple governance should strongly favour Theocracy: temple={temple_theocracies}/30, merchant={merchant_theocracies}/30"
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
