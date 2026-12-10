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
        catchment_m: 1800.,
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
        catchment_m: 3100.,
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
        catchment_m: 3400.,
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
