use super::*;
use crate::geography::Owned;
use crate::{
    civilization::{
        Cultures, Economy, Passage, RegionalPlaces, RegionalWays, Settlement, Settlements, Tract,
        Way,
    },
    hydrology::WaterNetwork,
    urban::{CityWork, District},
};
use atlas_catalogue::Closed;
use atlas_map::regions::rectangle;
use atlas_spatial::geometry::NativeGeos;
mod catalogues;
mod waterworks;
fn run_holdings(
    i: &StreetInputs<'_>,
    a: &AccessNetwork,
    seed: u64,
    c: &HoldingControls,
) -> Result<Holdings, String> {
    Holdings::generate(i, &Upstream::of(Holdings::ID).with(a), seed, c)
}
fn run_premises(
    i: &StreetInputs<'_>,
    a: &AccessNetwork,
    h: &Holdings,
    seed: u64,
    c: &PremisesControls,
) -> Result<Premises, String> {
    Premises::generate(i, &Upstream::of(Premises::ID).with(a).with(h), seed, c)
}
fn run_works(
    i: &StreetInputs<'_>,
    a: &AccessNetwork,
    h: &Holdings,
    p: &Premises,
    seed: u64,
    c: &ServiceControls,
) -> Result<LocalWorks, String> {
    let up = Upstream::of(LocalWorks::ID).with(a).with(h).with(p);
    LocalWorks::generate(i, &up, seed, c)
}
struct Town {
    k: NativeGeos,
    selection: Geometry,
    population: Settlements,
    economy: Economy,
    cultures: Cultures,
    ways: RegionalWays,
    places: RegionalPlaces,
    water: WaterNetwork,
    farms: WorkingLand,
}
impl Town {
    fn new() -> Self {
        let id = Id::from_name("village");
        let mut farms = WorkingLand::default();
        farms.tracts.push(Tract {
            id: Id::from_name("orchard"),
            settlement: id,
            geometry: rectangle(Bounds(155., 30., 220., 145.)),
            use_kind: LandUse::Orchard,
            intensity: 0.6,
            access: [202., 76.],
            crops: vec![],
        });
        Self {
            k: NativeGeos::new(0.001).unwrap(),
            selection: rectangle(Bounds(0., 0., 220., 160.)),
            population: Settlements::of(vec![Settlement {
                reach_m: 400.,
                development: 0.82,
                census: Some(62),
                ..Settlement::new(id, [80., 75.], rectangle(Bounds(0., 0., 170., 160.)))
            }]),
            ways: RegionalWays {
                segments: vec![Way {
                    id: Id::from_name("market road"),
                    from: id,
                    to: Id::NIL,
                    geometry: line([-20., 76.], [280., 76.]),
                    mode: Passage::Road,
                    use_weight: 0.8,
                    crossings: vec![],
                    causes: vec![],
                }],
                ..Default::default()
            },
            farms,
            economy: Default::default(),
            cultures: Default::default(),
            places: Default::default(),
            water: Default::default(),
        }
    }
    fn urban(&self) -> UrbanInputs<'_> {
        UrbanInputs {
            kernel: &self.k,
            selection: &self.selection,
            settlements: &self.population,
            economy: &self.economy,
            cultures: &self.cultures,
            ways: &self.ways,
            places: &self.places,
            water: &self.water,
            wildlife: None,
            opportunities: &[],
            height: &|p| Ok(9. + 0.01 * p[1]),
            ground: &|_| Ok(crate::urban::UrbanGround::default()),
        }
    }
    fn street<'a>(
        &'a self,
        u: &'a UrbanInputs<'a>,
        layout: Option<&'a CityLayout>,
    ) -> StreetInputs<'a> {
        StreetInputs {
            urban: u,
            working_land: &self.farms,
            layout,
            program: None,
            lineage: Lineage::of_world(146),
            ground: &|_| Ok(StreetGround::default()),
        }
    }
}
#[test]
fn standalone_refines_an_approach_into_accessible_farms_lots_buildings_and_services() {
    let town = Town::new();
    let u = town.urban();
    let i = town.street(&u, None);
    let a = AccessNetwork::generate(&i, 5, &Default::default()).unwrap();
    assert!(a
        .links
        .iter()
        .any(|l| l.inherited && l.source == Some(town.ways.segments[0].id)));
    assert!(a.links.iter().filter(|l| !l.inherited).count() > 3);
    let h = run_holdings(&i, &a, 7, &Default::default()).unwrap();
    assert!(h.lots.iter().any(|l| l.use_kind == HoldingUse::Orchard));
    assert!(h.lots.iter().all(|l| l.district.is_none()));
    assert_rights(&town, &a, &h);
    let p = run_premises(&i, &a, &h, 11, &Default::default()).unwrap();
    assert!(p.buildings.len() > 5);
    assert!(p.buildings.iter().all(|b| b.capacity >= b.occupants()
        && town
            .k
            .relation(
                &h.lots.iter().find(|l| l.id == b.lot).unwrap().geometry,
                &b.geometry,
                Predicate::Covers
            )
            .unwrap()));
    assert!(
        p.unplaced.is_empty(),
        "insufficient capacity: {:?}",
        p.unplaced
    );
    assert_eq!(p.buildings.iter().map(Building::occupants).sum::<u64>(), 62);
    let works = run_works(&i, &a, &h, &p, 21, &Default::default()).unwrap();
    assert_supported_services(&works);
    // Follow the public references used by the GIS reader after the draft is gone.
    let roads = a.features();
    let plots = h.features();
    let buildings = p.features();
    assert!(roads.iter().any(|road| road.layer == "roads"));
    assert!(buildings.iter().any(|b| b.layer == "buildings"));
    for b in &buildings {
        assert!(plots.iter().any(|plot| {
            plot.layer == "plots" && b.attributes["holding"] == serde_json::json!(plot.id)
        }));
    }
    for site in works.features() {
        assert_eq!(site.layer, "landmarks");
        let premises = &site.attributes["premises"];
        assert!(
            premises.is_null()
                || buildings
                    .iter()
                    .any(|b| *premises == serde_json::json!(b.id))
        );
    }
}
fn assert_supported_services(works: &LocalWorks) {
    assert!(!works.sites.is_empty());
    assert!(works.sites.iter().all(|s| !s.service_users.is_empty()
        && s.kind != ServiceKind::Mill
        && s.kind != ServiceKind::Shrine
        && s.kind != ServiceKind::CraftWard));
}
fn assert_rights(town: &Town, a: &AccessNetwork, h: &Holdings) {
    let roads = union(
        &town.k,
        a.links
            .iter()
            .map(|l| town.k.buffer(&l.axis(), l.width_m * 0.5).unwrap().unwrap())
            .collect(),
    )
    .unwrap()
    .unwrap();
    let shapes = h
        .lots
        .iter()
        .map(|l| l.geometry.clone())
        .collect::<Vec<_>>();
    assert!(town
        .k
        .intersection_areas(&roads, &shapes)
        .unwrap()
        .iter()
        .all(|v| *v < 0.07));
    let lots_area: f64 = shapes.iter().map(|s| town.k.area(s).unwrap()).sum();
    let together = town
        .k
        .area(&union(&town.k, shapes).unwrap().unwrap())
        .unwrap();
    assert!(lots_area - together < 0.3);
}
#[test]
fn district_density_changes_grain_and_respects_fixed_reservations_and_capacity() {
    let town = Town::new();
    let u = town.urban();
    let s = &town.population.centers[0];
    let reserve = rectangle(Bounds(35., 90., 70., 125.));
    let layout = |density| CityLayout {
        districts: vec![District {
            id: Id::from_name("quarter"),
            settlement: s.id,
            geometry: s.envelope.clone(),
            population: Some(20_000),
            demand: Demand {
                housing: 1.,
                density,
                access: 0.8,
                permeability: 0.8,
                ..Default::default()
            },
        }],
        works: vec![CityWork {
            id: Id::from_name("park"),
            settlement: s.id,
            kind: WorkKind::Park,
            geometry: reserve.clone(),
            width_m: 0.,
            related: vec![],
        }],
        ..Default::default()
    };
    let low = layout(0.12);
    let high = layout(0.94);
    let i = town.street(&u, Some(&high));
    let a = AccessNetwork::generate(&i, 5, &Default::default()).unwrap();
    let low =
        AccessNetwork::generate(&town.street(&u, Some(&low)), 5, &Default::default()).unwrap();
    let local = |a: &AccessNetwork| a.links.iter().filter(|l| !l.inherited).count();
    assert!(local(&a) > local(&low));
    let h = run_holdings(&i, &a, 7, &Default::default()).unwrap();
    assert!(h
        .lots
        .iter()
        .all(|l| l.district == Some(high.districts[0].id)
            && town
                .k
                .intersection_areas(&reserve, std::slice::from_ref(&l.geometry))
                .unwrap()[0]
                < 0.01));
    let p = run_premises(&i, &a, &h, 9, &Default::default()).unwrap();
    assert!(p.unplaced[&high.districts[0].id] > 1000);
    assert!(p
        .buildings
        .iter()
        .any(|b| matches!(b.form, Form::RowHouse | Form::Tenement)));
}
#[test]
fn a_bare_ground_selection_has_no_settlement_fabric() {
    let mut town = Town::new();
    town.population = Default::default();
    town.ways = Default::default();
    let u = town.urban();
    let i = town.street(&u, None);
    let a = AccessNetwork::generate(&i, 1, &Default::default()).unwrap();
    let h = run_holdings(&i, &a, 2, &Default::default()).unwrap();
    let p = run_premises(&i, &a, &h, 3, &Default::default()).unwrap();
    let s = run_works(&i, &a, &h, &p, 4, &Default::default()).unwrap();
    assert!(
        a.links.is_empty() && h.lots.is_empty() && p.buildings.is_empty() && s.sites.is_empty()
    );
}
#[test]
fn a_required_journey_needs_a_feasible_crossing_between_real_banks() {
    use crate::hydrology::{Outlet, OutletKind, Reach};
    let mut town = Town::new();
    town.ways = Default::default();
    let river = Id::from_name("mill stream");
    let make_reach = |width_m: f64| Reach {
        id: river,
        pinned: false,
        downstream: None,
        outlet: Outlet {
            id: river,
            kind: OutletKind::External,
            position: [80., 0.],
        },
        geometry: line([80., -30.], [80., 190.]),
        contributing_area_m2: 1e7,
        runoff_m3_s: 7.,
        perennial: true,
        width_m,
        depth_m: 1.6,
        stages_m: [9.5, 9.2],
        slope: 0.002,
        metric: true,
    };
    let c = StreetControls {
        requests: vec![RouteRequest {
            id: Id::from_name("trip"),
            from: [15., 60.],
            to: [150., 60.],
        }],
        ..Default::default()
    };
    // An unbridgeable 52 m river channel refuses a street-scale crossing.
    town.water.reaches.push(make_reach(52.));
    {
        let u = town.urban();
        let i = town.street(&u, None);
        assert!(AccessNetwork::generate(&i, 103, &c).is_err());
    }
    // A physically feasible 10 m river bridges automatically without a hidden toggle.
    town.water.reaches[0] = make_reach(10.);
    let u = town.urban();
    let i = town.street(&u, None);
    let streets = AccessNetwork::generate(&i, 103, &c).unwrap();
    assert!(streets
        .crossings
        .iter()
        .any(|x| x.bridge && x.water == river && town.k.length(&x.geometry).unwrap() >= 9.9));
    let lots = run_holdings(&i, &streets, 7, &Default::default()).unwrap();
    let shape = &streets.water[0];
    for lot in &lots.lots {
        assert!(
            town.k
                .intersection_areas(shape, std::slice::from_ref(&lot.geometry))
                .unwrap()[0]
                < 0.02
        );
    }
}
#[test]
fn a_reserved_workshop_requires_eligible_ground_and_its_own_bounded_clearance() {
    let town = Town::new();
    let mut u = town.urban();
    let a;
    let h;
    let l;
    {
        let i = town.street(&u, None);
        a = AccessNetwork::generate(&i, 9, &Default::default()).unwrap();
        h = run_holdings(&i, &a, 8, &Default::default()).unwrap();
        l = h
            .lots
            .iter()
            .filter(|l| {
                l.use_kind == HoldingUse::WorkYard && town.k.area(&l.geometry).unwrap() > 95.
            })
            .max_by(|a, b| {
                town.k
                    .area(&a.geometry)
                    .unwrap()
                    .total_cmp(&town.k.area(&b.geometry).unwrap())
            })
            .unwrap()
            .clone();
    }
    let target = Id::from_name("pottery");
    let c = PremisesControls {
        density: 0.,
        requests: vec![BuildingRequest {
            id: target,
            use_kind: Occupation::Workshop,
            near: l.entry,
            within_m: 3.,
            holding: Some(l.id),
        }],
        ..Default::default()
    };
    // Physically infeasible cliff slope (> 0.45 grade) refuses a foundation.
    u.height = &|p| Ok(9. + 0.85 * p[0] + 0.85 * p[1]);
    {
        let i_cliff = town.street(&u, None);
        assert!(run_premises(&i_cliff, &a, &h, 11, &c).is_err());
    }
    // Feasible wooded ground clears automatically without a hidden toggle and emits bounded clearance.
    u.height = &|p| Ok(9. + 0.01 * p[1]);
    let mut i = town.street(&u, None);
    i.ground = &|_| {
        Ok(StreetGround {
            woodland: 0.98,
            ..Default::default()
        })
    };
    let p = run_premises(&i, &a, &h, 11, &c).unwrap();
    assert!(p.buildings.iter().any(|b| b.id == target && b.lot == l.id));
    let (cause, cleared) = p.cover_clearance().next().unwrap();
    assert_eq!(cause, target);
    assert!(town
        .k
        .relation(&l.geometry, cleared, Predicate::Covers)
        .unwrap());
}
#[test]
fn permitted_grade_queries_interpolate_roads_and_do_not_change_land_beyond_the_work() {
    let k = NativeGeos::new(0.001).unwrap();
    let a = AccessNetwork {
        grades: vec![RoadGrade {
            cause: Id::from_name("graded lane"),
            support: rectangle(Bounds(0., -2., 50., 2.)),
            axis: polyline_geom(&[[0., 0.], [25., 0.8], [50., 0.]]),
            ends_m: [35., 40.],
        }],
        ..Default::default()
    };
    let p = Premises {
        foundations: vec![Foundation {
            building: Id::from_name("platform"),
            support: rectangle(Bounds(20., 1., 25., 9.)),
            height_m: Some(36.),
            clear_cover: false,
        }],
        ..Default::default()
    };
    let mut ops = a.grade_operations();
    ops.extend(p.grade_operations());
    let grading = LocalGrading::new(&k, &ops).unwrap();
    assert!(grading.height([42., 0.], 20.).unwrap() > 39.);
    assert_eq!(grading.height([23., 1.5], 20.).unwrap(), 36.);
    assert_eq!(grading.height([0., 12.], 20.).unwrap(), 20.);
}

#[test]
fn curved_streets_and_organic_convergence_squares_replace_straight_spokes() {
    let mut town = Town::new();
    town.selection = rectangle(Bounds(-100., -100., 360., 320.));
    town.population.centers[0].census = Some(420);
    town.population.centers[0].envelope = rectangle(Bounds(-40., -40., 280., 240.));
    town.population.centers[0].center = [120., 100.];
    let id = town.population.centers[0].id;
    town.ways.segments = vec![
        Way {
            id: Id::from_name("west-east road"),
            from: id,
            to: Id::NIL,
            geometry: line([-100., 100.], [360., 100.]),
            mode: Passage::Road,
            use_weight: 2.0,
            crossings: vec![],
            causes: vec![],
        },
        Way {
            id: Id::from_name("north spur"),
            from: id,
            to: Id::NIL,
            geometry: line([120., 100.], [120., 320.]),
            mode: Passage::Road,
            use_weight: 1.5,
            crossings: vec![],
            causes: vec![],
        },
    ];
    let u = town.urban();
    let i = town.street(&u, None);
    let a = AccessNetwork::generate(&i, 31, &StreetControls::default()).unwrap();
    let curved_approaches = a
        .links
        .iter()
        .filter(|l| {
            l.inherited && l.path.len() > 2 && l.length_m() > distance(l.from, l.to) * 1.001
        })
        .count();
    assert!(
        curved_approaches > 0,
        "inherited regional approaches should curve locally instead of staying dead-straight chords"
    );
    let curved_local = a
        .links
        .iter()
        .filter(|l| !l.inherited && l.path.len() > 2)
        .count();
    assert!(
        curved_local >= 3,
        "local streets should be curved polylines, got {curved_local}"
    );
    assert!(
        !a.squares.is_empty(),
        "street convergence should form at least one organic open square"
    );
    let sq = &a.squares[0];
    let area = town.k.area(&sq.geometry).unwrap();
    let perim = town
        .k
        .length(&town.k.boundary(&sq.geometry).unwrap().unwrap())
        .unwrap();
    let iq = 4. * std::f64::consts::PI * area / (perim * perim).max(1.);
    assert!(
        area >= 220. && iq < 0.96,
        "convergence square should be real and non-circular: area={area:.0}, iq={iq:.3}"
    );
    assert!(
        a.features()
            .iter()
            .any(|f| f.layer == "plots" && f.kind == "square"),
        "convergence squares must publish on plots/square"
    );
    let h = run_holdings(&i, &a, 31, &Default::default()).unwrap();
    assert!(
        h.lots.iter().all(|l| {
            town.k
                .intersection_areas(&sq.geometry, std::slice::from_ref(&l.geometry))
                .unwrap()[0]
                < 0.5
        }),
        "holdings must not overwrite convergence square interiors"
    );
}

#[test]
fn dense_district_cuts_interior_back_lanes_while_hamlet_keeps_countryside_tracks() {
    // 1. Dense 320x320 m city district: no buildable interior should sit > 48 m from a street/alley.
    let mut city_town = Town::new();
    city_town.selection = rectangle(Bounds(0., 0., 320., 320.));
    city_town.ways.segments.clear();
    city_town.farms.tracts.clear();
    let sid = city_town.population.centers[0].id;
    let district_poly = rectangle(Bounds(10., 10., 310., 310.));
    city_town.population.centers[0].envelope = district_poly.clone();
    let layout = CityLayout {
        districts: vec![District {
            id: Id::from_name("dense-ward"),
            settlement: sid,
            geometry: district_poly,
            population: Some(12_000),
            demand: Demand {
                housing: 0.95,
                density: 0.92,
                permeability: 0.85,
                access: 0.85,
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    let u = city_town.urban();
    let i = city_town.street(&u, Some(&layout));
    let dense = AccessNetwork::generate(&i, 41, &StreetControls::default()).unwrap();
    let axes: Vec<Geometry> = dense.links.iter().map(Link::axis).collect();
    let idx = city_town.k.index(&axes).unwrap();
    let mut worst_depth = 0.0_f64;
    for y in (40..=280).step_by(30) {
        for x in (40..=280).step_by(30) {
            let p = [x as f64, y as f64];
            if let Some(near) = idx.nearest(Position::XY(p)).unwrap() {
                let d = city_town.k.distance(&pt(p), &axes[near]).unwrap();
                worst_depth = worst_depth.max(d);
            }
        }
    }
    assert!(
        worst_depth < 48.0,
        "dense city district blocks must not leave hollow > 48 m interiors, worst={worst_depth:.1} m"
    );

    // 2. Small 45-person hamlet with outer farmland: stays low-density and emits countryside Tracks.
    let mut hamlet = Town::new();
    hamlet.selection = rectangle(Bounds(-120., -120., 420., 320.));
    hamlet.population.centers[0].census = Some(45);
    hamlet.population.centers[0].development = 0.25;
    hamlet.population.centers[0].envelope = rectangle(Bounds(20., 20., 160., 140.));
    hamlet.farms.tracts = vec![Tract {
        id: Id::from_name("outer-field"),
        settlement: sid,
        geometry: rectangle(Bounds(180., 20., 390., 260.)),
        use_kind: LandUse::Arable,
        intensity: 0.5,
        access: [290., 130.],
        crops: vec![],
    }];
    let hu = hamlet.urban();
    let hi = hamlet.street(&hu, None);
    let ha = AccessNetwork::generate(&hi, 43, &StreetControls::default()).unwrap();
    let core_area = ha.areas.iter().find(|a| a.farm.is_none()).unwrap();
    assert!(
        core_area.demand.density < 0.35,
        "45-person hamlet must stay low-density, got {:.2}",
        core_area.demand.density
    );
    assert!(
        ha.links.iter().any(|l| l.kind == StreetKind::Track),
        "hamlet with outer farmland should generate countryside Track links"
    );
}

#[test]
fn order_controls_curvature_and_steep_hills_produce_pedestrian_stairs() {
    let mut town = Town::new();
    town.selection = rectangle(Bounds(0., 0., 260., 260.));
    town.ways.segments.clear();
    town.farms.tracts.clear();
    let sid = town.population.centers[0].id;
    let ward = rectangle(Bounds(10., 10., 250., 250.));
    town.population.centers[0].envelope = ward.clone();
    let layout = CityLayout {
        districts: vec![District {
            id: Id::from_name("hill-ward"),
            settlement: sid,
            geometry: ward,
            population: Some(8_000),
            demand: Demand {
                housing: 0.9,
                density: 0.85,
                permeability: 0.8,
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    let sinuosity = |a: &AccessNetwork| -> f64 {
        let mut num = 0.;
        let mut den = 0.;
        for l in a
            .links
            .iter()
            .filter(|l| !l.inherited && l.length_m() > 14.)
        {
            num += l.length_m();
            den += distance(l.from, l.to);
        }
        num / den.max(1.)
    };
    let u = town.urban();
    let i = town.street(&u, Some(&layout));
    let organic = AccessNetwork::generate(
        &i,
        61,
        &StreetControls {
            order: 0.05,
            ..Default::default()
        },
    )
    .unwrap();
    let planned = AccessNetwork::generate(
        &i,
        61,
        &StreetControls {
            order: 0.95,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        sinuosity(&organic) > sinuosity(&planned) + 0.004,
        "organic streets ({:.4}) should curve more than planned streets ({:.4})",
        sinuosity(&organic),
        sinuosity(&planned)
    );

    // Steep 23% hillside slope triggers stepped pedestrian alleys automatically.
    let mut steep_u = town.urban();
    let slope_height = |p: Point| Ok(12. + 0.23 * p[1]);
    steep_u.height = &slope_height;
    let steep_i = town.street(&steep_u, Some(&layout));
    let steep = AccessNetwork::generate(&steep_i, 61, &StreetControls::default()).unwrap();
    assert!(
        steep
            .links
            .iter()
            .any(|l| l.stairs && l.kind == StreetKind::Alley),
        "23% hillside ward should generate stepped pedestrian alleys automatically"
    );
}

#[test]
fn diffuse_hamlet_to_dense_district_continuum_avoids_beltways() {
    let loop_ratio = |a: &AccessNetwork| -> f64 {
        let local: Vec<&Link> = a.links.iter().filter(|l| !l.inherited).collect();
        if local.is_empty() {
            return 0.;
        }
        let mut nodes = BTreeSet::new();
        for l in &local {
            nodes.insert(l.from_node);
            nodes.insert(l.to_node);
        }
        let excess = local.len().saturating_sub(nodes.len().saturating_sub(1));
        excess as f64 / local.len() as f64
    };

    // 1. Tiny 45-person rural hamlet on an open 600x600 m countryside selection.
    let mut hamlet = Town::new();
    hamlet.selection = rectangle(Bounds(-300., -300., 300., 300.));
    hamlet.farms.tracts.clear();
    let hid = hamlet.population.centers[0].id;
    hamlet.population.centers[0] = Settlement {
        reach_m: 450.,
        development: 0.18,
        census: Some(45),
        ..Settlement::new(hid, [0., 0.], rectangle(Bounds(-260., -260., 260., 260.)))
    };
    hamlet.ways.segments = vec![Way {
        id: Id::from_name("country lane"),
        from: hid,
        to: Id::NIL,
        geometry: line([-300., 0.], [300., 0.]),
        mode: Passage::Track,
        use_weight: 0.4,
        crossings: vec![],
        causes: vec![],
    }];
    let hu = hamlet.urban();
    let hi = hamlet.street(&hu, None);
    let ha = AccessNetwork::generate(&hi, 71, &StreetControls::default()).unwrap();
    let hamlet_local = ha.links.iter().filter(|l| !l.inherited).count();
    assert!(
        (2..=36).contains(&hamlet_local),
        "45-person hamlet should stay sparse and diffuse, got {hamlet_local} local links"
    );
    assert!(
        ha.links.iter().any(|l| l.kind == StreetKind::Track),
        "diffuse hamlet fringes should naturally produce rural Track links"
    );
    assert!(
        loop_ratio(&ha) < 0.35,
        "diffuse hamlet must not enclose itself in a dense ring-road grid, loop_ratio={:.2}",
        loop_ratio(&ha)
    );

    // 2. Dense 360x360 m city district through the exact same grower.
    let mut city = Town::new();
    city.selection = rectangle(Bounds(0., 0., 360., 360.));
    city.ways.segments.clear();
    city.farms.tracts.clear();
    let cid = city.population.centers[0].id;
    let ward = rectangle(Bounds(10., 10., 350., 350.));
    city.population.centers[0].envelope = ward.clone();
    let layout = CityLayout {
        districts: vec![District {
            id: Id::from_name("urban-ward"),
            settlement: cid,
            geometry: ward,
            population: Some(14_000),
            demand: Demand {
                housing: 0.95,
                density: 0.92,
                permeability: 0.85,
                access: 0.85,
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    let cu = city.urban();
    let ci = city.street(&cu, Some(&layout));
    let ca = AccessNetwork::generate(&ci, 71, &StreetControls::default()).unwrap();
    let city_local = ca.links.iter().filter(|l| !l.inherited).count();
    assert!(
        city_local > hamlet_local * 2,
        "dense city district ({city_local}) should build far richer street fabric than a 45-person hamlet ({hamlet_local})"
    );
    assert!(
        loop_ratio(&ca) > loop_ratio(&ha),
        "city district loop closure ({:.2}) should exceed diffuse hamlet ({:.2})",
        loop_ratio(&ca),
        loop_ratio(&ha)
    );
}

#[test]
fn coupled_street_styles_produce_distinct_geometry_from_existing_identifiers() {
    use crate::{
        crafts::Craft,
        hydrology::{Outlet, OutletKind, Reach},
        urban::{
            CityCharter, CityCraft, CivicOrder, DistrictProgram, DistrictTrait, EconomicRole,
            SocialCharacter, SupportedTrait,
        },
    };

    let make_case = |name: &str,
                     order: CivicOrder,
                     social: SocialCharacter,
                     traits: Vec<DistrictTrait>,
                     craft: Option<Craft>,
                     slope_y: f64,
                     add_river: bool,
                     seed: u64|
     -> AccessNetwork {
        let mut town = Town::new();
        town.selection = rectangle(Bounds(0., 0., 340., 340.));
        town.ways.segments.clear();
        town.farms.tracts.clear();
        let sid = town.population.centers[0].id;
        let did = Id::from_name(name);
        let ward = rectangle(Bounds(15., 15., 325., 325.));
        town.population.centers[0].envelope = ward.clone();
        if add_river {
            let rid = Id::from_name("canal-river");
            town.water.reaches.push(Reach {
                id: rid,
                pinned: false,
                downstream: None,
                outlet: Outlet {
                    id: rid,
                    kind: OutletKind::External,
                    position: [15., 340.],
                },
                geometry: line([12., 0.], [12., 340.]),
                contributing_area_m2: 1e7,
                runoff_m3_s: 12.,
                perennial: true,
                width_m: 14.,
                depth_m: 2.0,
                stages_m: [8., 7.8],
                slope: 0.001,
                metric: true,
            });
        }
        let layout = CityLayout {
            districts: vec![District {
                id: did,
                settlement: sid,
                geometry: ward.clone(),
                population: Some(9_000),
                demand: Demand {
                    housing: 0.85,
                    trade: 0.55,
                    civic: 0.55,
                    green: if traits.contains(&DistrictTrait::Greenwood) {
                        0.85
                    } else {
                        0.30
                    },
                    work: if traits.contains(&DistrictTrait::FireHearth) {
                        0.90
                    } else {
                        0.35
                    },
                    density: 0.85,
                    permeability: 0.78,
                    access: 0.80,
                },
            }],
            ..Default::default()
        };
        let posture = order.item().posture;
        let program = CityProgram {
            charters: vec![CityCharter {
                settlement: sid,
                civic_order: order,
                posture,
                practised_craft: craft.map(|c| CityCraft {
                    craft: c,
                    strength: 0.9,
                    source: None,
                    cause: "test".into(),
                }),
                causes: vec!["test".into()],
            }],
            districts: vec![DistrictProgram {
                id: did,
                settlement: sid,
                name: Some(name.into()),
                center: [170., 170.],
                catchment_m: 300.,
                role: EconomicRole::Households,
                social,
                traits: traits
                    .into_iter()
                    .map(|kind| SupportedTrait { kind, source: None })
                    .collect(),
                civic_order: order,
                posture,
                demand: layout.districts[0].demand,
                causes: vec!["test".into()],
            }],
            ..Default::default()
        };
        let mut u = town.urban();
        let h_fn = |p: Point| Ok(12. + slope_y * p[1]);
        u.height = &h_fn;
        let mut i = town.street(&u, Some(&layout));
        i.program = Some(&program);
        AccessNetwork::generate(&i, seed, &StreetControls::default()).unwrap()
    };

    let formal = make_case(
        "autocratic-ward",
        CivicOrder::Autocracy,
        SocialCharacter::Guild,
        vec![DistrictTrait::Ossuary],
        Some(Craft::Salt),
        0.005,
        false,
        83,
    );
    let radial = make_case(
        "sanctuary-ward",
        CivicOrder::Theocracy,
        SocialCharacter::Guild,
        vec![DistrictTrait::HallowedGround],
        Some(Craft::Hallowed),
        0.005,
        false,
        83,
    );
    let grove = make_case(
        "greenwood-ward",
        CivicOrder::Freehold,
        SocialCharacter::Estates,
        vec![DistrictTrait::Greenwood],
        Some(Craft::Greenwood),
        0.005,
        false,
        83,
    );
    let hillside = make_case(
        "terrace-ward",
        CivicOrder::CouncilOfElders,
        SocialCharacter::FreeCommons,
        vec![DistrictTrait::AuroraSpire],
        Some(Craft::Aurora),
        0.16,
        false,
        83,
    );
    let waterfront = make_case(
        "wharf-ward",
        CivicOrder::MerchantCouncil,
        SocialCharacter::Guild,
        vec![DistrictTrait::PressureVault],
        Some(Craft::Pressure),
        0.005,
        true,
        83,
    );
    let veil_hits = (100..112)
        .filter(|&seed| {
            make_case(
                "veil-ward",
                CivicOrder::Democracy,
                SocialCharacter::Newcomers,
                vec![DistrictTrait::Veil],
                Some(Craft::Veil),
                0.005,
                false,
                seed,
            )
            .areas[0]
                .style
                == StreetStyle::VeilFractured
        })
        .count();
    let foundry = make_case(
        "hearth-ward",
        CivicOrder::MerchantCouncil,
        SocialCharacter::Guild,
        vec![DistrictTrait::FireHearth],
        Some(Craft::Fire),
        0.005,
        false,
        83,
    );

    let resolved: BTreeSet<StreetStyle> =
        [&formal, &radial, &grove, &hillside, &waterfront, &foundry]
            .into_iter()
            .map(|a| a.areas[0].style)
            .collect();
    assert!(
        resolved.len() >= 5,
        "coupled identifiers should resolve into genuinely diverse StreetStyles, got {resolved:?}"
    );
    assert!(
        veil_hits >= 8,
        "Veil craft + Veil trait should favour VeilFractured across seeds, got {veil_hits}/12"
    );
    assert_eq!(grove.areas[0].style, StreetStyle::GroveWeaving);
    assert!(
        grove.squares.iter().any(|s| s.label == "Grove clearing"),
        "Greenwood/Estates GroveWeaving ward should weave around Grove clearings"
    );
    assert_eq!(hillside.areas[0].style, StreetStyle::TerracedHillside);
    assert_eq!(formal.areas[0].style, StreetStyle::FormalOrthogonal);
    assert_eq!(radial.areas[0].style, StreetStyle::RadialCompass);
    assert_eq!(foundry.areas[0].style, StreetStyle::FoundrySpines);

    let sinuosity = |a: &AccessNetwork| -> f64 {
        let mut num = 0.;
        let mut den = 0.;
        for l in a
            .links
            .iter()
            .filter(|l| !l.inherited && l.length_m() > 14.)
        {
            num += l.length_m();
            den += distance(l.from, l.to);
        }
        num / den.max(1.)
    };
    assert!(
        sinuosity(&grove) > sinuosity(&formal) + 0.004,
        "GroveWeaving ({:.4}) should be visibly curvier than Autocracy FormalOrthogonal ({:.4})",
        sinuosity(&grove),
        sinuosity(&formal)
    );
}

fn developable_area_m2(k: &dyn SpatialKernel, area: &Neighborhood, access: &AccessNetwork) -> f64 {
    let mut blockers: Vec<Geometry> = Vec::new();
    for l in &access.links {
        if let Ok(Some(b)) = k.buffer(&l.axis(), l.width_m * 0.5) {
            blockers.push(b);
        }
    }
    for sq in &access.squares {
        blockers.push(sq.geometry.clone());
    }
    let Some(taken) = k.union_all(&blockers).ok().flatten() else {
        return k.area(&area.geometry).unwrap_or(0.0);
    };
    k.overlay(&area.geometry, &taken, Overlay::Difference)
        .ok()
        .flatten()
        .and_then(|g| k.area(&g).ok())
        .unwrap_or(0.0)
}

#[test]
fn dense_city_blocks_fill_faces_without_hollow_centers_or_slivers() {
    let mut city = Town::new();
    city.selection = rectangle(Bounds(0., 0., 360., 360.));
    city.ways.segments.clear();
    city.farms.tracts.clear();
    let cid = city.population.centers[0].id;
    let ward = rectangle(Bounds(10., 10., 350., 350.));
    city.population.centers[0].envelope = ward.clone();
    let layout = CityLayout {
        districts: vec![District {
            id: Id::from_name("dense-ward"),
            settlement: cid,
            geometry: ward,
            population: Some(14_000),
            demand: Demand {
                housing: 0.92,
                trade: 0.70,
                civic: 0.55,
                density: 0.92,
                permeability: 0.85,
                access: 0.85,
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    let u = city.urban();
    let i = city.street(&u, Some(&layout));
    let access = AccessNetwork::generate(&i, 91, &StreetControls::default()).unwrap();
    let holdings = run_holdings(&i, &access, 91, &HoldingControls::default()).unwrap();

    assert_rights(&city, &access, &holdings);
    let area = &access.areas[0];
    let dev_m2 = developable_area_m2(&city.k, area, &access);
    let lot_m2: f64 = holdings
        .lots
        .iter()
        .map(|l| city.k.area(&l.geometry).unwrap())
        .sum();
    let fill = lot_m2 / dev_m2.max(1.0);
    assert!(
        fill > 0.85,
        "dense urban blocks must fill >85% of developable face area without hollow centers, got {:.1}% ({} lots)",
        fill * 100.0,
        holdings.lots.len()
    );
    let min_area = holdings
        .lots
        .iter()
        .map(|l| city.k.area(&l.geometry).unwrap())
        .fold(f64::INFINITY, f64::min);
    assert!(
        min_area >= 24.0,
        "corner sliver merging must eliminate sub-24 m² shards, found {min_area:.1} m²"
    );
    assert!(
        holdings.lots.iter().any(|l| l.corner),
        "intersections in a dense street network should flag corner holdings"
    );
    for l in &holdings.lots {
        let a = city.k.area(&l.geometry).unwrap();
        assert!(
            l.frontage_m >= 2.0 && l.depth_m >= 4.0 && a > 0.0,
            "measured frontage/depth must stay valid, got front={} depth={} area={}",
            l.frontage_m,
            l.depth_m,
            a
        );
    }
}

#[test]
fn continuous_parcel_intensity_spaces_rural_village_homesteads_vs_dense_district() {
    // 1. Open rural village (pop 350, 320x320 m envelope > 4.5 ha).
    let mut village = Town::new();
    village.selection = rectangle(Bounds(0., 0., 360., 360.));
    village.ways.segments.clear();
    village.farms.tracts.clear();
    village.population.centers[0].census = Some(350);
    village.population.centers[0].development = 0.35;
    village.population.centers[0].center = [180., 180.];
    village.population.centers[0].envelope = rectangle(Bounds(20., 20., 340., 340.));
    let vu = village.urban();
    let vi = village.street(&vu, None);
    let va = AccessNetwork::generate(&vi, 97, &StreetControls::default()).unwrap();
    let vh = run_holdings(&vi, &va, 97, &HoldingControls::default()).unwrap();

    assert_rights(&village, &va, &vh);
    assert!(
        vh.lots.len() >= 4,
        "350-person village should still produce inhabited homesteads, got {}",
        vh.lots.len()
    );
    let v_dev = developable_area_m2(&village.k, &va.areas[0], &va);
    let v_lot: f64 = vh
        .lots
        .iter()
        .map(|l| village.k.area(&l.geometry).unwrap())
        .sum();
    let v_fill = v_lot / v_dev.max(1.0);
    assert!(
        v_fill < 0.55,
        "rural village must leave open green space around cottages instead of wall-to-wall fill, got {:.1}% ({} lots)",
        v_fill * 100.0,
        vh.lots.len()
    );
    let detached = vh
        .lots
        .iter()
        .enumerate()
        .filter(|(idx, a)| {
            vh.lots.iter().enumerate().all(|(j, b)| {
                j == *idx || village.k.distance(&a.geometry, &b.geometry).unwrap_or(99.) > 1.0
            })
        })
        .count();
    assert!(
        detached * 2 >= vh.lots.len(),
        "at least half of village homesteads should have >1 m open green separation from neighbors, got {detached}/{}",
        vh.lots.len()
    );
}

#[test]
fn parcel_profiles_couple_to_existing_identifiers_and_working_land_fields() {
    use crate::urban::{
        CityCharter, CivicOrder, DistrictProgram, DistrictTrait, EconomicRole, SocialCharacter,
        SupportedTrait,
    };

    let run_ward = |name: &str,
                    order: CivicOrder,
                    social: SocialCharacter,
                    traits: Vec<DistrictTrait>,
                    density: f64|
     -> Holdings {
        let mut town = Town::new();
        town.selection = rectangle(Bounds(0., 0., 340., 340.));
        town.ways.segments.clear();
        town.farms.tracts.clear();
        let sid = town.population.centers[0].id;
        let did = Id::from_name(name);
        let ward = rectangle(Bounds(15., 15., 325., 325.));
        town.population.centers[0].envelope = ward.clone();
        let layout = CityLayout {
            districts: vec![District {
                id: did,
                settlement: sid,
                geometry: ward,
                population: Some(10_000),
                demand: Demand {
                    housing: 0.85,
                    trade: 0.50,
                    civic: 0.45,
                    green: if traits.contains(&DistrictTrait::Greenwood) {
                        0.80
                    } else {
                        0.25
                    },
                    density,
                    permeability: 0.78,
                    access: 0.80,
                    ..Default::default()
                },
            }],
            ..Default::default()
        };
        let posture = order.item().posture;
        let program = CityProgram {
            charters: vec![CityCharter {
                settlement: sid,
                civic_order: order,
                posture,
                practised_craft: None,
                causes: vec!["test".into()],
            }],
            districts: vec![DistrictProgram {
                id: did,
                settlement: sid,
                name: Some(name.into()),
                center: [170., 170.],
                catchment_m: 300.,
                role: EconomicRole::Households,
                social,
                traits: traits
                    .into_iter()
                    .map(|kind| SupportedTrait { kind, source: None })
                    .collect(),
                civic_order: order,
                posture,
                demand: layout.districts[0].demand,
                causes: vec!["test".into()],
            }],
            ..Default::default()
        };
        let u = town.urban();
        let mut i = town.street(&u, Some(&layout));
        i.program = Some(&program);
        let access = AccessNetwork::generate(&i, 103, &StreetControls::default()).unwrap();
        run_holdings(&i, &access, 103, &HoldingControls::default()).unwrap()
    };

    let tenements = run_ward(
        "tenement-ward",
        CivicOrder::MerchantCouncil,
        SocialCharacter::Tenements,
        vec![],
        0.92,
    );
    let estates = run_ward(
        "estates-ward",
        CivicOrder::Freehold,
        SocialCharacter::Estates,
        vec![DistrictTrait::Greenwood],
        0.55,
    );
    let mean = |xs: &[f64]| xs.iter().sum::<f64>() / xs.len().max(1) as f64;
    let ten_front = mean(
        &tenements
            .lots
            .iter()
            .map(|l| l.frontage_m)
            .collect::<Vec<_>>(),
    );
    let est_front = mean(
        &estates
            .lots
            .iter()
            .map(|l| l.frontage_m)
            .collect::<Vec<_>>(),
    );
    let ten_stand = mean(
        &tenements
            .lots
            .iter()
            .map(|l| l.standing)
            .collect::<Vec<_>>(),
    );
    let est_stand = mean(&estates.lots.iter().map(|l| l.standing).collect::<Vec<_>>());
    assert!(
        est_front > ten_front * 1.25,
        "Estates mean frontage ({est_front:.1} m) should clearly exceed Tenements ({ten_front:.1} m)"
    );
    assert!(
        est_stand > ten_stand + 0.18,
        "Estates mean standing ({est_stand:.2}) should clearly exceed Tenements ({ten_stand:.2})"
    );

    // Working-land arable tract produces multiple fields plus a sited Farmstead.
    let mut farm_town = Town::new();
    farm_town.selection = rectangle(Bounds(0., 0., 360., 360.));
    farm_town.farms.tracts = vec![Tract {
        id: Id::from_name("arable-tract"),
        settlement: farm_town.population.centers[0].id,
        use_kind: LandUse::Arable,
        geometry: rectangle(Bounds(130., 40., 340., 280.)),
        intensity: 0.75,
        access: [130., 160.],
        crops: vec![],
    }];
    let fu = farm_town.urban();
    let fi = farm_town.street(&fu, None);
    let fa = AccessNetwork::generate(&fi, 103, &StreetControls::default()).unwrap();
    let fh = run_holdings(&fi, &fa, 103, &HoldingControls::default()).unwrap();
    let tract_id = Id::from_name("arable-tract");
    let farm_area_id = fa
        .areas
        .iter()
        .find(|a| a.tract == Some(tract_id))
        .expect("working tract neighborhood")
        .id;
    let tract_lots: Vec<&Holding> = fh.lots.iter().filter(|l| l.area == farm_area_id).collect();
    let fields = tract_lots
        .iter()
        .filter(|l| l.use_kind == HoldingUse::Field)
        .count();
    let farmsteads = tract_lots
        .iter()
        .filter(|l| l.use_kind == HoldingUse::Farmstead)
        .count();
    assert!(
        fields >= 2 && farmsteads >= 1,
        "arable tract should subdivide into >=2 Fields plus >=1 Farmstead, got {fields} fields and {farmsteads} farmsteads"
    );
}

#[test]
fn large_dense_district_fills_without_mid_district_voids() {
    let mut city = Town::new();
    city.selection = rectangle(Bounds(0., 0., 620., 520.));
    city.ways.segments.clear();
    city.farms.tracts.clear();
    let cid = city.population.centers[0].id;
    let ward = rectangle(Bounds(10., 10., 610., 510.));
    city.population.centers[0].center = [310., 260.];
    city.population.centers[0].envelope = ward.clone();
    let layout = CityLayout {
        districts: vec![District {
            id: Id::from_name("large-ward"),
            settlement: cid,
            geometry: ward,
            population: Some(25_000),
            demand: Demand {
                housing: 0.94,
                trade: 0.65,
                civic: 0.55,
                density: 0.92,
                permeability: 0.85,
                access: 0.85,
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    let u = city.urban();
    let i = city.street(&u, Some(&layout));
    let access = AccessNetwork::generate(&i, 109, &StreetControls::default()).unwrap();
    let holdings = run_holdings(&i, &access, 109, &HoldingControls::default()).unwrap();

    let dev_m2 = developable_area_m2(&city.k, &access.areas[0], &access);
    let lot_m2: f64 = holdings
        .lots
        .iter()
        .map(|l| city.k.area(&l.geometry).unwrap())
        .sum();
    let fill = lot_m2 / dev_m2.max(1.0);
    assert!(
        fill > 0.78,
        "30 ha dense district must fill across its full tract instead of stopping mid-district, got {:.1}% ({} links, {} lots)",
        fill * 100.0,
        access.links.len(),
        holdings.lots.len()
    );
}

#[test]
fn dense_urban_premises_fill_buildable_lots_while_rural_cottages_stay_compact() {
    let mut city = Town::new();
    city.selection = rectangle(Bounds(0., 0., 280., 240.));
    city.ways.segments.clear();
    city.farms.tracts.clear();
    let cid = city.population.centers[0].id;
    let ward = rectangle(Bounds(10., 10., 270., 230.));
    city.population.centers[0].center = [140., 120.];
    city.population.centers[0].envelope = ward.clone();
    let layout = CityLayout {
        districts: vec![District {
            id: Id::from_name("dense-ward"),
            settlement: cid,
            geometry: ward,
            population: Some(6_000),
            demand: Demand {
                housing: 0.94,
                trade: 0.60,
                work: 0.45,
                civic: 0.35,
                density: 0.90,
                permeability: 0.80,
                access: 0.82,
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    let u = city.urban();
    let i = city.street(&u, Some(&layout));
    let a = AccessNetwork::generate(&i, 211, &StreetControls::default()).unwrap();
    let h = run_holdings(&i, &a, 211, &HoldingControls::default()).unwrap();
    let p = run_premises(&i, &a, &h, 211, &PremisesControls::default()).unwrap();

    let buildable: Vec<&Holding> = h
        .lots
        .iter()
        .filter(|l| {
            matches!(
                l.use_kind,
                HoldingUse::Dwelling
                    | HoldingUse::Trading
                    | HoldingUse::WorkYard
                    | HoldingUse::Civic
            )
        })
        .collect();
    assert!(buildable.len() >= 30, "expected >= 30 buildable urban lots");
    let occupied_lots: BTreeSet<Id> = p.buildings.iter().map(|b| b.lot).collect();
    let occ_share = occupied_lots.len() as f64 / buildable.len() as f64;
    assert!(
        occ_share >= 0.85,
        "dense urban ward should occupy >= 85% of buildable lots (no coin-flip drops), got {:.1}%",
        occ_share * 100.0
    );

    let lot_map: BTreeMap<Id, &Holding> = h.lots.iter().map(|l| (l.id, l)).collect();
    let mut built_area = 0.0;
    let mut occ_lot_area = 0.0;
    for b in &p.buildings {
        let lot = lot_map[&b.lot];
        assert!(
            city.k
                .relation(&lot.geometry, &b.geometry, Predicate::Covers)
                .unwrap(),
            "building {} must lie strictly inside its parcel",
            b.id
        );
        built_area += city.k.area(&b.geometry).unwrap();
    }
    for id in &occupied_lots {
        occ_lot_area += city.k.area(&lot_map[id].geometry).unwrap();
    }
    let coverage_ratio = built_area / occ_lot_area.max(1.0);
    assert!(
        coverage_ratio >= 0.72,
        "dense urban built coverage across occupied lots should exceed 72%, got {:.1}%",
        coverage_ratio * 100.0
    );

    // Zero overlaps between dense footprints.
    let shapes: Vec<Geometry> = p.buildings.iter().map(|b| b.geometry.clone()).collect();
    let sum_a: f64 = shapes.iter().map(|g| city.k.area(g).unwrap()).sum();
    let union_a = city
        .k
        .area(&union(&city.k, shapes).unwrap().unwrap())
        .unwrap();
    assert!(
        sum_a - union_a < 0.5,
        "urban footprints must not overlap (excess {:.2} m²)",
        sum_a - union_a
    );

    // Compare with a small standalone hamlet (census = 42): detached compact cottages + paced count.
    let mut hamlet = Town::new();
    hamlet.population.centers[0].census = Some(42);
    hamlet.population.centers[0].development = 0.25;
    hamlet.selection = rectangle(Bounds(0., 0., 360., 320.));
    hamlet.population.centers[0].envelope = rectangle(Bounds(10., 10., 320., 300.));
    let hu = hamlet.urban();
    let hi = hamlet.street(&hu, None);
    let ha = AccessNetwork::generate(&hi, 212, &StreetControls::default()).unwrap();
    let hh = run_holdings(&hi, &ha, 212, &HoldingControls::default()).unwrap();
    let hp = run_premises(&hi, &ha, &hh, 212, &PremisesControls::default()).unwrap();

    assert!(
        hp.unplaced.is_empty(),
        "hamlet must house its full census: {:?}",
        hp.unplaced
    );
    assert!(
        hp.buildings.len() <= 32,
        "42-person hamlet should pace building count rather than generating ghost rows, got {}",
        hp.buildings.len()
    );
    let hlot_map: BTreeMap<Id, &Holding> = hh.lots.iter().map(|l| (l.id, l)).collect();
    let rural_ratios: Vec<f64> = hp
        .buildings
        .iter()
        .map(|b| {
            hamlet.k.area(&b.geometry).unwrap()
                / hamlet.k.area(&hlot_map[&b.lot].geometry).unwrap().max(1.0)
        })
        .collect();
    let rural_mean = rural_ratios.iter().sum::<f64>() / rural_ratios.len().max(1) as f64;
    assert!(
        rural_mean < coverage_ratio - 0.25,
        "rural hamlet cottages ({:.1}% lot fill) should stay far more compact than dense city blocks ({:.1}%)",
        rural_mean * 100.0,
        coverage_ratio * 100.0
    );
}

#[test]
fn standing_segregation_and_trade_clustering_differentiate_streets() {
    use crate::urban::{CityCharter, CityProgram, DistrictProgram, EconomicRole};
    let mut city = Town::new();
    city.selection = rectangle(Bounds(0., 0., 340., 280.));
    city.ways.segments.clear();
    city.farms.tracts.clear();
    let cid = city.population.centers[0].id;
    let ward = rectangle(Bounds(10., 10., 330., 270.));
    city.population.centers[0].center = [170., 140.];
    city.population.centers[0].envelope = ward.clone();
    let did = Id::from_name("market-quarter");
    let layout = CityLayout {
        districts: vec![District {
            id: did,
            settlement: cid,
            geometry: ward,
            population: Some(5_000),
            demand: Demand {
                housing: 0.45,
                trade: 0.95,
                work: 0.90,
                civic: 0.35,
                density: 0.84,
                permeability: 0.78,
                access: 0.80,
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    let posture = CivicOrder::Autocracy.item().posture;
    let program = CityProgram {
        charters: vec![CityCharter {
            settlement: cid,
            civic_order: CivicOrder::Autocracy,
            posture,
            practised_craft: None,
            causes: vec![],
        }],
        districts: vec![DistrictProgram {
            id: did,
            settlement: cid,
            name: None,
            center: [170., 140.],
            catchment_m: 160.,
            role: EconomicRole::Market,
            social: SocialCharacter::Guild,
            traits: vec![],
            civic_order: CivicOrder::Autocracy,
            posture,
            demand: layout.districts[0].demand,
            causes: vec![],
        }],
        destinations: vec![],
    };
    let u = city.urban();
    let mut i = city.street(&u, Some(&layout));
    i.program = Some(&program);
    let a = AccessNetwork::generate(&i, 223, &StreetControls::default()).unwrap();
    let h = run_holdings(&i, &a, 223, &HoldingControls::default()).unwrap();

    let clustered = run_premises(
        &i,
        &a,
        &h,
        223,
        &PremisesControls {
            trade_clustering: 0.95,
            ..Default::default()
        },
    )
    .unwrap();
    let unclustered = run_premises(
        &i,
        &a,
        &h,
        223,
        &PremisesControls {
            trade_clustering: 0.0,
            ..Default::default()
        },
    )
    .unwrap();

    let same_street_match_rate = |p: &Premises| -> f64 {
        let mut by_street: BTreeMap<Id, Vec<TradeSpecialty>> = BTreeMap::new();
        for b in &p.buildings {
            if let Some(tr) = b.trade {
                by_street.entry(b.street).or_default().push(tr);
            }
        }
        let (mut same, mut total) = (0usize, 0usize);
        for trades in by_street.values() {
            for a_idx in 0..trades.len() {
                for b_idx in (a_idx + 1)..trades.len() {
                    total += 1;
                    if trades[a_idx] == trades[b_idx] {
                        same += 1;
                    }
                }
            }
        }
        same as f64 / total.max(1) as f64
    };
    let c_rate = same_street_match_rate(&clustered);
    let u_rate = same_street_match_rate(&unclustered);
    assert!(
        c_rate > u_rate + 0.08,
        "high trade_clustering ({:.3}) should clearly increase same-street trade pairing over 0.0 ({:.3})",
        c_rate,
        u_rate
    );
    assert!(
        clustered
            .buildings
            .iter()
            .any(|b| b.premises_kind.is_some() && b.tier >= 2),
        "guild market quarter should elevate prime premises to tier >= 2"
    );
}

#[test]
fn mixed_use_occupancy_and_unique_odd_even_street_addresses() {
    let mut city = Town::new();
    city.selection = rectangle(Bounds(0., 0., 280., 220.));
    city.ways.segments.clear();
    city.farms.tracts.clear();
    let cid = city.population.centers[0].id;
    let ward = rectangle(Bounds(10., 10., 270., 210.));
    city.population.centers[0].center = [140., 110.];
    city.population.centers[0].envelope = ward.clone();
    let layout = CityLayout {
        districts: vec![District {
            id: Id::from_name("craft-ward"),
            settlement: cid,
            geometry: ward,
            population: Some(3_200),
            demand: Demand {
                housing: 0.72,
                trade: 0.82,
                work: 0.85,
                civic: 0.30,
                density: 0.84,
                permeability: 0.76,
                access: 0.80,
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    let u = city.urban();
    let i = city.street(&u, Some(&layout));
    let a = AccessNetwork::generate(&i, 241, &StreetControls::default()).unwrap();
    let h = run_holdings(&i, &a, 241, &HoldingControls::default()).unwrap();
    let p = run_premises(&i, &a, &h, 241, &PremisesControls::default()).unwrap();

    // Mixed-use shops and workshops carry residential upper-floor capacity and house occupants.
    let mixed_shops = p
        .buildings
        .iter()
        .filter(|b| b.use_kind == Occupation::Shop && b.capacity > 0 && b.occupants() > 0)
        .count();
    let mixed_workshops = p
        .buildings
        .iter()
        .filter(|b| b.use_kind == Occupation::Workshop && b.capacity > 0 && b.occupants() > 0)
        .count();
    assert!(
        mixed_shops >= 2 && mixed_workshops >= 2,
        "expected mixed-use shops ({mixed_shops}) and workshops ({mixed_workshops}) to house upper-floor occupants"
    );

    // Every building has a unique positive address_number per published_way, with both odd and even sides.
    let mut per_way: BTreeMap<Id, Vec<u32>> = BTreeMap::new();
    for b in &p.buildings {
        assert!(b.address_number >= 1, "missing street address on {}", b.id);
        per_way
            .entry(b.published_way)
            .or_default()
            .push(b.address_number);
    }
    let mut has_both_parities = false;
    for (way, nums) in &per_way {
        let unique: BTreeSet<u32> = nums.iter().copied().collect();
        assert_eq!(
            unique.len(),
            nums.len(),
            "duplicate street numbers on way {way}"
        );
        if nums.iter().any(|n| n % 2 == 1) && nums.iter().any(|n| n % 2 == 0) {
            has_both_parities = true;
        }
    }
    assert!(
        has_both_parities,
        "expected two-sided streets to carry both odd and even address numbers"
    );
}

#[test]
fn local_works_scales_by_settlement_need_and_deduplicates_inherited_works() {
    use crate::{
        civilization::{Place, PlaceKind},
        urban::{
            CityCharter, CityProgram, Destination, DestinationKind, DistrictProgram, EconomicRole,
        },
    };
    // 1. Small 55-person hamlet: gets communal works (well / meeting-ground) without urban spam
    //    (zero schools, zero sanitation, <= 1 market).
    let mut hamlet = Town::new();
    hamlet.population.centers[0].census = Some(55);
    hamlet.population.centers[0].development = 0.22;
    hamlet.selection = rectangle(Bounds(0., 0., 360., 320.));
    hamlet.population.centers[0].envelope = rectangle(Bounds(10., 10., 320., 300.));
    let hu = hamlet.urban();
    let hi = hamlet.street(&hu, None);
    let ha = AccessNetwork::generate(&hi, 301, &StreetControls::default()).unwrap();
    let hh = run_holdings(&hi, &ha, 301, &HoldingControls::default()).unwrap();
    let hp = run_premises(&hi, &ha, &hh, 301, &PremisesControls::default()).unwrap();
    let hw = run_works(&hi, &ha, &hh, &hp, 301, &ServiceControls::default()).unwrap();
    assert!(
        hw.sites.iter().all(|s| !matches!(
            s.kind,
            ServiceKind::School | ServiceKind::Sanitation | ServiceKind::CraftWard
        )),
        "55-person non-magical hamlet should not receive schools, urban sanitation, or craft wards: {:?}",
        hw.sites.iter().map(|s| s.kind).collect::<Vec<_>>()
    );
    assert!(
        hw.sites
            .iter()
            .filter(|s| s.kind == ServiceKind::Market)
            .count()
            <= 1,
        "small hamlet should not spawn multiple markets"
    );

    // 2. Dense city ward (380x320 m): sites realistic bounded counts, deduplicates inherited
    //    RegionalPlaces (Academy) and CityProgram MajorWorks (Market), and reuses premises
    //    records cleanly without emitting duplicate building polygons on landmarks.
    let mut city = Town::new();
    city.selection = rectangle(Bounds(0., 0., 380., 320.));
    city.ways.segments.clear();
    city.farms.tracts.clear();
    let cid = city.population.centers[0].id;
    let ward = rectangle(Bounds(10., 10., 370., 310.));
    city.population.centers[0].center = [190., 160.];
    city.population.centers[0].envelope = ward.clone();
    let did = Id::from_name("civic-ward");
    let layout = CityLayout {
        districts: vec![District {
            id: did,
            settlement: cid,
            geometry: ward,
            population: Some(8_500),
            demand: Demand {
                housing: 0.90,
                trade: 0.78,
                work: 0.70,
                civic: 0.75,
                density: 0.88,
                permeability: 0.80,
                access: 0.82,
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    let posture = CivicOrder::MerchantCouncil.item().posture;
    let base_program = CityProgram {
        charters: vec![CityCharter {
            settlement: cid,
            civic_order: CivicOrder::MerchantCouncil,
            posture,
            practised_craft: None,
            causes: vec![],
        }],
        districts: vec![DistrictProgram {
            id: did,
            settlement: cid,
            name: None,
            center: [190., 160.],
            catchment_m: 200.,
            role: EconomicRole::Market,
            social: SocialCharacter::Guild,
            traits: vec![],
            civic_order: CivicOrder::MerchantCouncil,
            posture,
            demand: layout.districts[0].demand,
            causes: vec![],
        }],
        destinations: vec![],
    };
    let u = city.urban();
    let mut i = city.street(&u, Some(&layout));
    i.program = Some(&base_program);
    let a = AccessNetwork::generate(&i, 307, &StreetControls::default()).unwrap();
    let h = run_holdings(&i, &a, 307, &HoldingControls::default()).unwrap();
    let p = run_premises(&i, &a, &h, 307, &PremisesControls::default()).unwrap();
    let w = run_works(&i, &a, &h, &p, 307, &ServiceControls::default()).unwrap();

    // Bounded counts (no 50-market urban spam) and single-authority premises reuse on features().
    assert!(
        w.sites
            .iter()
            .filter(|s| s.kind == ServiceKind::Market)
            .count()
            <= 3,
        "380x320 m ward should have at most 3 spaced markets"
    );
    assert!(
        w.sites
            .iter()
            .filter(|s| s.kind == ServiceKind::School)
            .count()
            <= 2,
        "380x320 m ward should have at most 2 spaced schools"
    );
    for (site, feat) in w.sites.iter().zip(w.features()) {
        if site.premises.is_some() {
            assert!(
                matches!(feat.geometry, Geometry::Point { .. }),
                "building-housed facility {} must publish a point reference instead of duplicating building geometry",
                site.id
            );
        }
    }

    // Adding an inherited Regional Academy + City MajorWork Market suppresses local School & Market.
    city.places.sites.push(Place {
        id: Id::from_name("grand-academy"),
        kind: PlaceKind::Academy,
        center: [190., 160.],
        geometry: rectangle(Bounds(175., 145., 205., 175.)),
        sponsor: cid,
        settlement: cid,
        purpose: "academy".into(),
        archetype: None,
        evidence: vec![],
        access: None,
        condition: 0.9,
        name: None,
    });
    let mut dedup_program = base_program.clone();
    dedup_program.destinations.push(Destination {
        id: Id::from_name("grand-bazaar"),
        settlement: cid,
        center: [190., 160.],
        area_m2: 2400.,
        kind: DestinationKind::MajorWork,
        label: "Grand Market Hall".into(),
        influence_m: 380.,
        completion: Default::default(),
        park: false,
        source: None,
        cause: String::new(),
    });
    let u2 = city.urban();
    let mut i2 = city.street(&u2, Some(&layout));
    i2.program = Some(&dedup_program);
    let w_dedup = run_works(&i2, &a, &h, &p, 307, &ServiceControls::default()).unwrap();
    assert_eq!(
        w_dedup
            .sites
            .iter()
            .filter(|s| matches!(s.kind, ServiceKind::School | ServiceKind::Market))
            .count(),
        0,
        "inherited Academy + MajorWork Market should suppress duplicate local schools and markets"
    );
}

#[test]
fn evidenced_magic_craft_wards_appear_only_with_active_craft_or_trait() {
    use crate::{
        crafts::Craft,
        urban::{CityCharter, CityCraft, CityProgram, DistrictProgram, EconomicRole},
    };
    let mut city = Town::new();
    city.selection = rectangle(Bounds(0., 0., 300., 260.));
    city.ways.segments.clear();
    city.farms.tracts.clear();
    let cid = city.population.centers[0].id;
    let ward = rectangle(Bounds(10., 10., 290., 250.));
    city.population.centers[0].center = [150., 130.];
    city.population.centers[0].envelope = ward.clone();
    let did = Id::from_name("hallowed-ward");
    let layout = CityLayout {
        districts: vec![District {
            id: did,
            settlement: cid,
            geometry: ward,
            population: Some(5_000),
            demand: Demand {
                housing: 0.85,
                trade: 0.55,
                civic: 0.85,
                density: 0.84,
                permeability: 0.78,
                access: 0.80,
                ..Default::default()
            },
        }],
        ..Default::default()
    };
    let posture = CivicOrder::Theocracy.item().posture;
    let make_program = |craft: Option<Craft>| CityProgram {
        charters: vec![CityCharter {
            settlement: cid,
            civic_order: CivicOrder::Theocracy,
            posture,
            practised_craft: craft.map(|c| CityCraft {
                craft: c,
                strength: 0.85,
                source: Some(Id::from_name("sanctum")),
                cause: "sanctum".into(),
            }),
            causes: vec![],
        }],
        districts: vec![DistrictProgram {
            id: did,
            settlement: cid,
            name: None,
            center: [150., 130.],
            catchment_m: 160.,
            role: EconomicRole::Learned,
            social: SocialCharacter::Guild,
            traits: vec![],
            civic_order: CivicOrder::Theocracy,
            posture,
            demand: layout.districts[0].demand,
            causes: vec![],
        }],
        destinations: vec![],
    };

    let u = city.urban();
    let plain_prog = make_program(None);
    let mut i_plain = city.street(&u, Some(&layout));
    i_plain.program = Some(&plain_prog);
    let a_plain = AccessNetwork::generate(&i_plain, 313, &StreetControls::default()).unwrap();
    let h_plain = run_holdings(&i_plain, &a_plain, 313, &HoldingControls::default()).unwrap();
    let p_plain = run_premises(
        &i_plain,
        &a_plain,
        &h_plain,
        313,
        &PremisesControls::default(),
    )
    .unwrap();
    let w_plain = run_works(
        &i_plain,
        &a_plain,
        &h_plain,
        &p_plain,
        313,
        &ServiceControls::default(),
    )
    .unwrap();
    assert!(
        w_plain
            .sites
            .iter()
            .all(|s| s.kind != ServiceKind::CraftWard),
        "non-magical ward must emit zero CraftWard facilities"
    );

    let magic_prog = make_program(Some(Craft::Hallowed));
    let mut i_magic = city.street(&u, Some(&layout));
    i_magic.program = Some(&magic_prog);
    let a_magic = AccessNetwork::generate(&i_magic, 313, &StreetControls::default()).unwrap();
    let h_magic = run_holdings(&i_magic, &a_magic, 313, &HoldingControls::default()).unwrap();
    let p_magic = run_premises(
        &i_magic,
        &a_magic,
        &h_magic,
        313,
        &PremisesControls::default(),
    )
    .unwrap();
    let w_magic = run_works(
        &i_magic,
        &a_magic,
        &h_magic,
        &p_magic,
        313,
        &ServiceControls::default(),
    )
    .unwrap();
    assert!(
        w_magic
            .sites
            .iter()
            .any(|s| s.kind == ServiceKind::CraftWard && s.craft == Some(Craft::Hallowed)),
        "Hallowed-craft ward should emit an evidenced CraftWard facility"
    );
}
