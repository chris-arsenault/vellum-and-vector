use atlas_generation_v2::{
    geography::{Owned, Upstream},
    hydrology::*,
    spatial::xy,
};
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use atlas_publication::identity::Lineage;
use atlas_spatial::geometry::NativeGeos;

fn run_water(
    d: &Domain<'_>,
    seed: u64,
    c: &WaterControls,
    ice: &IceGeography,
    parent: Option<&WaterNetwork>,
) -> Result<WaterNetwork, String> {
    WaterNetwork::generate(
        d,
        &Upstream::of(WaterNetwork::ID).with(ice),
        seed,
        c,
        parent,
    )
}

fn mountain<'a>(k: &'a NativeGeos, temperature: f64, rain: f64) -> Domain<'a> {
    let bounds = Bounds(0., 0., 7200., 4800.);
    Domain {
        kernel: k,
        bounds,
        outline: rectangle(bounds),
        spacing: 300.,
        adaptive: 1,
        scale: atlas_generation_v2::scale::ScaleContext::from_lengths(
            bounds, 300., 1, false, false,
        ),
        lineage: Lineage::of_world(42),
        detail: Detail::World,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        presences: Default::default(),
        sample: Box::new(move |[x, y]| {
            // Tributary slopes fall toward a main valley running east to the coast.
            let coast = 6550. - x;
            let valley = (y - 2400.).abs() * 0.095;
            let h = if coast > 0. {
                coast * 0.082 + valley * (coast / 1200.).min(1.)
            } else {
                coast * 0.04
            };
            Ok(Site {
                height: h,
                coast,
                inland_sea: false,
                permeability: 0.24,
                hardness: 0.5,
                crater: false,
                climate: HydroClimate {
                    temperature_c: temperature - h * 0.013,
                    seasonal_range_c: 3.,
                    rainfall_mm_year: rain,
                    marine_exposure: 0.2,
                    aurora_source: Some(Id::from_name("aurora")),
                    aurora_potential: 0.65,
                },
                ..Site::default()
            })
        }),
    }
}
#[test]
fn snow_supply_feeds_downslope_ice_and_charges_only_supported_ice() {
    let k = NativeGeos::new(0.001).unwrap();
    let mut controls = IceControls::default();
    controls
        .shaping
        .protected
        .push(rectangle(Bounds(0., 0., 400., 4800.)));
    let past = atlas_generation_v2::past::WorldPast::typical();
    let cool =
        IceGeography::generate(&mountain(&k, 5., 1300.), 13, &controls, &past, None).unwrap();
    let hot =
        IceGeography::generate(&mountain(&k, 34., 1300.), 13, &controls, &past, None).unwrap();
    assert!(
        cool.records.iter().any(|f| f.kind == "glacier")
            && cool.records.iter().any(|f| f.kind == "moraine")
    );
    assert!(cool.meltwater.iter().any(|m| m.volume_m3_year > 1_000.) && !cool.aurora.is_empty());
    assert!(hot.meltwater.is_empty() && hot.aurora.is_empty());
    // The ice wore the ground along its glacier, and left the protected strip as it was.
    let reshaped = Reshaped::new(cool.reshaping.as_deref().unwrap(), &k).unwrap();
    let glacier = cool
        .records
        .iter()
        .find(|f| f.kind == "glacier" && k.bounds(&f.geometry).unwrap().0 > 400.)
        .unwrap();
    let pos = xy(k.line_at(&glacier.geometry, 0.5).unwrap());
    assert!(reshaped.displacement(pos, 10.).unwrap() < -1.);
    assert_eq!(reshaped.displacement([200., 2500.], 10.).unwrap(), 0.);
}

#[test]
fn wet_basins_have_a_connected_hierarchy_and_regional_crops_keep_the_network() {
    let k = NativeGeos::new(0.001).unwrap();
    let ice = IceGeography::default();
    let d = mountain(&k, 14., 1500.);
    let dry = mountain(&k, 14., 60.);
    let c = WaterControls::default();
    let wet = run_water(&d, 101, &c, &ice, None).unwrap();
    let sparse = run_water(&dry, 101, &c, &ice, None).unwrap();
    assert!(wet.reaches.len() > sparse.reaches.len() + 5);
    assert!(wet
        .reaches
        .iter()
        .any(|r| r.outlet.kind == OutletKind::Ocean));
    for r in &wet.reaches {
        if let Some(id) = r.downstream {
            let next = wet.reaches.iter().find(|v| v.id == id).unwrap();
            assert_eq!(next.outlet.id, r.outlet.id);
            assert!(next.contributing_area_m2 >= r.contributing_area_m2);
        }
    }
    let trunk = wet
        .reaches
        .iter()
        .filter(|r| matches!(r.geometry, Geometry::LineString { .. }))
        .max_by(|a, b| {
            k.length(&a.geometry)
                .unwrap()
                .total_cmp(&k.length(&b.geometry).unwrap())
        })
        .unwrap();
    let midway = xy(k.line_at(&trunk.geometry, 0.5).unwrap());
    let b = Bounds(
        midway[0] - 140.,
        midway[1] - 140.,
        midway[0] + 140.,
        midway[1] + 140.,
    );
    let city = Domain {
        bounds: b,
        outline: rectangle(b),
        detail: Detail::Metric,
        ..d
    };
    let local = run_water(&city, 34, &c, &ice, Some(&wet)).unwrap();
    let part = local.reaches.iter().find(|r| r.id == trunk.id).unwrap();
    assert!(
        part.metric
            && part.outlet.id == trunk.outlet.id
            && k.length(&part.geometry).unwrap() < k.length(&trunk.geometry).unwrap()
    );
    let cross = Geometry::LineString {
        coordinates: vec![Position::xy(b.0, b.1), Position::xy(b.2, b.3)],
    };
    assert!(local
        .crossings(&k, &cross)
        .unwrap()
        .iter()
        .any(|x| x.reach == part.id && x.width_m > 0. && x.depth_m > 0.));
}

#[test]
fn drainage_distinguishes_inland_marine_water_from_a_closed_saline_basin() {
    let k = NativeGeos::new(0.001).unwrap();
    let base = mountain(&k, 10., 120.);
    let domain = Domain {
        sample: Box::new(|p| {
            let [x, y] = p;
            let coast = 6200. - x;
            let bowl = ((x - 3200.) / 1400.).powi(2) + ((y - 2400.) / 1400.).powi(2);
            let h = if coast < 0. {
                -15.
            } else {
                (bowl * 180.).min(190.) + coast * 0.012
            };
            Ok(Site {
                height: h,
                coast,
                inland_sea: true,
                permeability: 0.2,
                hardness: 0.5,
                crater: bowl < 0.8,
                // Semi-arid: the bowl's own catchment fills it part way and no further.
                climate: HydroClimate {
                    temperature_c: 10.,
                    rainfall_mm_year: 450.,
                    ..Default::default()
                },
                ..Site::default()
            })
        }),
        ..base
    };
    let water = run_water(
        &domain,
        3,
        &WaterControls {
            density: 1.,
            closure: 1.,
            ..Default::default()
        },
        &IceGeography::default(),
        None,
    )
    .unwrap();
    assert!(water.lakes.iter().any(|l| l.saline
        && l.crater
        && l.outlet.kind == OutletKind::ClosedBasin
        && l.stage_m > l.bed_m));
    assert!(
        water
            .reaches
            .iter()
            .any(|r| r.outlet.kind == OutletKind::InlandSea)
            || water
                .reaches
                .iter()
                .all(|r| r.outlet.kind != OutletKind::Ocean)
    );
    assert!(water
        .lakes
        .iter()
        .all(|l| k.bounds(&l.geometry).unwrap().2 < 6200.));
}

#[test]
fn exact_courses_construct_confluences_and_reject_a_disconnected_instruction() {
    let k = NativeGeos::new(0.001).unwrap();
    let d = mountain(&k, 14., 1100.);
    let trunk = Id::from_name("trunk");
    let tributary = Id::from_name("tributary");
    let meeting = [4600., 2400.];
    let mut c = WaterControls {
        courses: vec![
            RiverPin {
                id: tributary,
                course: vec![[2400., 3900.], meeting],
                exact: true,
                joins: Some(trunk),
                tolerance_m: 0.,
            },
            RiverPin {
                id: trunk,
                course: vec![[800., 2400.], meeting, [6550., 2400.]],
                exact: true,
                joins: None,
                tolerance_m: 0.,
            },
        ],
        requirements: vec![
            WaterRequirement::Confluence {
                first: tributary,
                second: trunk,
                near: meeting,
                tolerance_m: 0.01,
            },
            WaterRequirement::SameRiver {
                first: tributary,
                second: trunk,
            },
        ],
        ..Default::default()
    };
    let water = run_water(&d, 2, &c, &IceGeography::default(), None).unwrap();
    assert_eq!(water.downstream(tributary).last().unwrap().id, trunk);
    c.courses[0].course[1][1] += 60.;
    assert!(run_water(&d, 2, &c, &IceGeography::default(), None)
        .unwrap_err()
        .contains("confluence"));
}

#[test]
fn lake_shore_tracks_the_rotated_basin_at_its_water_level() {
    let k = NativeGeos::new(0.001).unwrap();
    let base = mountain(&k, 10., 110.);
    let height = |[x, y]: [f64; 2]| {
        let a = (0.8 * (x - 3300.) + 0.6 * (y - 2350.)) / 1650.;
        let b = (-0.6 * (x - 3300.) + 0.8 * (y - 2350.)) / 850.;
        (220. * (a * a + b * b)).min(240.) + 0.01 * (6400. - x)
    };
    let domain = Domain {
        sample: Box::new(move |p| {
            Ok(Site {
                height: height(p),
                coast: 6400. - p[0],
                inland_sea: false,
                permeability: 0.4,
                hardness: 0.5,
                crater: false,
                // Semi-arid: the basin holds a closed lake short of its rim.
                climate: HydroClimate {
                    rainfall_mm_year: 450.,
                    temperature_c: 15.,
                    ..Default::default()
                },
                ..Site::default()
            })
        }),
        ..base
    };
    let water = run_water(
        &domain,
        413,
        &WaterControls {
            closure: 1.,
            ..Default::default()
        },
        &IceGeography::default(),
        None,
    )
    .unwrap();
    let lake = water.lakes.iter().find(|l| l.saline).unwrap();
    let mut errors = vec![];
    for ring in atlas_map::regions::boundary_lines(&lake.geometry) {
        for pair in ring.windows(2) {
            let p = xy(pair[0]);
            let q = xy(pair[1]);
            errors.push((height([(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5]) - lake.stage_m).abs());
        }
    }
    let good = errors.iter().filter(|&&e| e < 3.).count();
    assert!(
        good as f64 > 0.90 * errors.len() as f64,
        "{good}/{} shoreline segments on the water datum",
        errors.len()
    );
}

#[test]
fn accretion_adds_only_authorized_shallows_that_cross_datum() {
    let k = NativeGeos::new(0.001).unwrap();
    let cause = Id::from_name("delta");
    let land = rectangle(Bounds(-100., -80., 0., 80.));
    let axis = Geometry::LineString {
        coordinates: vec![Position::xy(-10., 0.), Position::xy(80., 0.)],
    };
    let support = rectangle(Bounds(-10., -16., 80., 12.));
    let water = WaterNetwork {
        amendments: vec![Amendment {
            kind: Earthwork::ShoreAccretion,
            cause,
            axis,
            support,
            radius_m: 16.,
            displacement_m: 2.,
        }],
        ..Default::default()
    };
    let bed = |p: [f64; 2]| Ok(-p[0] * 0.05);
    let added = water.emerged_shore(&k, &land, &bed).unwrap();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].0, cause);
    let added = &added[0].1;
    let at = |p| {
        k.relation(
            added,
            &Geometry::Point {
                coordinates: Position::XY(p),
            },
            atlas_map::spatial::Predicate::Covers,
        )
        .unwrap()
    };
    assert!(at([15., 0.]) && !at([53., 0.]) && !at([-5., 0.]) && !at([5., 14.]));
    assert!(k.bounds(added).unwrap().2 < 41.);
    assert!(water
        .emerged_shore(&k, &land, &|_| Ok(-20.))
        .unwrap()
        .is_empty());
    let mut previous_fill = water.clone();
    previous_fill.amendments.push(Amendment {
        kind: Earthwork::Alluvium,
        displacement_m: 5.,
        ..water.amendments[0].clone()
    });
    assert!(previous_fill
        .emerged_shore(&k, &land, &|_| Ok(-2.5))
        .unwrap()
        .is_empty());
}
