use super::*;
use crate::geography::Owned;
use crate::{
    civilization::{
        Cultures, Economy, Passage, RegionalPlaces, RegionalWays, Settlement, SettlementRole,
        Settlements, Tract, Way,
    },
    hydrology::WaterNetwork,
    urban::{CityWork, District},
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::regions::rectangle;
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
        });
        Self {
            k: NativeGeos::new(0.001).unwrap(),
            selection: rectangle(Bounds(0., 0., 220., 160.)),
            population: Settlements {
                centers: vec![Settlement {
                    id,
                    name: None,
                    center: [80., 75.],
                    envelope: rectangle(Bounds(0., 0., 170., 160.)),
                    role: SettlementRole::Market,
                    reach_m: 400.,
                    development: 0.82,
                    census: Some(62),
                    satellite_of: None,
                    evidence: vec![],
                }],
                population: vec![],
            },
            ways: RegionalWays {
                segments: vec![Way {
                    id: Id::from_name("market road"),
                    from: id,
                    to: Id::NIL,
                    geometry: line([-20., 76.], [280., 76.]),
                    mode: Passage::Road,
                    use_weight: 0.8,
                    crossings: vec![],
                }],
                journeys: vec![],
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
            opportunities: &[],
            height: &|p| Ok(9. + 0.01 * p[1]),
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
}
fn assert_supported_services(works: &LocalWorks) {
    assert!(!works.sites.is_empty());
    assert!(works.sites.iter().all(|s| !s.service_users.is_empty()
        && s.kind != ServiceKind::Well
        && s.kind != ServiceKind::Mill
        && s.kind != ServiceKind::Shrine));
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
    town.water.reaches.push(Reach {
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
        width_m: 10.,
        depth_m: 1.6,
        stages_m: [9.5, 9.2],
        slope: 0.002,
        metric: true,
    });
    let u = town.urban();
    let i = town.street(&u, None);
    let mut c = StreetControls {
        requests: vec![RouteRequest {
            id: Id::from_name("trip"),
            from: [15., 60.],
            to: [150., 60.],
        }],
        ..Default::default()
    };
    assert!(AccessNetwork::generate(&i, 103, &c).is_err());
    c.allow_bridges = true;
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
    let u = town.urban();
    let mut i = town.street(&u, None);
    let a = AccessNetwork::generate(&i, 9, &Default::default()).unwrap();
    let h = run_holdings(&i, &a, 8, &Default::default()).unwrap();
    let l = h
        .lots
        .iter()
        .find(|l| l.use_kind == HoldingUse::WorkYard && town.k.area(&l.geometry).unwrap() > 95.)
        .unwrap();
    let target = Id::from_name("pottery");
    let mut c = PremisesControls {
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
    i.ground = &|_| {
        Ok(StreetGround {
            woodland: 0.98,
            ..Default::default()
        })
    };
    assert!(run_premises(&i, &a, &h, 11, &c).is_err());
    c.permit_clearance = true;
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
            from: [0., 0.],
            to: [50., 0.],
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
