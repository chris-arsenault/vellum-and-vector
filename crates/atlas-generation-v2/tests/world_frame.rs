use atlas_generation_v2::scale::{Geography, Projection, Quality, Scale, WorldFrame};
use atlas_map::{spatial::SpatialKernel, Bounds};
use atlas_spatial::geometry::NativeGeos;

#[test]
fn poles_retain_longitude_and_only_longitude_wraps() {
    let b = Bounds(100., -20., 1100., 480.);
    for projection in [Projection::EqualArea, Projection::EvenDegrees] {
        let g = Geography {
            cylindrical: true,
            south: -90.,
            north: 90.,
            projection,
        };
        let f = WorldFrame {
            bounds: b,
            geography: Some(g),
        };
        for lat in [-90., -51., 0., 32., 90.] {
            assert!((g.latitude(b, g.northing(b, lat)) - lat).abs() < 1e-6);
        }
        let field = |p: [f64; 2]| (p[0] / 143.).sin() + p[1];
        assert!((f.sample([121., 480.], field) - f.sample([1121., 480.], field)).abs() < 1e-8);
        assert!((f.sample([121., 480.], field) - f.sample([669., 480.], field)).abs() > 0.1);
        assert!((f.sample([121., 480.], field) - f.sample([121., -20.], field)).abs() > 400.);
    }
}

#[test]
fn hierarchy_and_selected_quality_both_control_the_physical_sampling() {
    use atlas_generation_v2::scale::{ScaleBand, ScaleContext};
    let standard = Scale::default().child(7.2e11, 1, None);
    let fine = Scale::default().child(7.2e11, 1, Some(Quality::Fine));
    assert!((standard.nominal_resolve_m(None).powi(2) / 1e6 - 8.).abs() < 1e-6);
    assert!((standard.nominal_resolve_m(None) / fine.nominal_resolve_m(None) - 2.).abs() < 1e-6);
    let nested = fine.child(2.88e10, 1, None);
    assert!(
        nested.level > fine.level
            && nested.nominal_resolve_m(None) < fine.nominal_resolve_m(None) / 4.
    );

    // Continuous physical-extent observable length: a 200x150 km province jumped directly from
    // World gets the exact same resolve_m and ScaleBand as one stepped through Country.
    let province = Bounds(0., 0., 200_000., 150_000.);
    let direct = Scale::default().child(200_000. * 150_000., 1, None);
    let stepped = standard.child(200_000. * 150_000., 1, None);
    assert!(
        (direct.measures(province, None).resolve_m - stepped.measures(province, None).resolve_m)
            .abs()
            < 1e-6
    );

    let country_ctx = ScaleContext::of(
        Bounds(0., 0., 1_000_000., 720_000.),
        standard,
        None,
        true,
        Some(20_000.),
    );
    let province_ctx = ScaleContext::of(
        province,
        stepped,
        None,
        true,
        Some(country_ctx.least_region_km2),
    );
    let local_ctx = ScaleContext::of(
        Bounds(0., 0., 40_000., 30_000.),
        stepped.child(1.2e9, 1, None),
        None,
        true,
        Some(province_ctx.least_region_km2),
    );
    assert_eq!(country_ctx.band, ScaleBand::Country);
    assert_eq!(province_ctx.band, ScaleBand::Province);
    assert_eq!(local_ctx.band, ScaleBand::Local);
    assert!(country_ctx.least_region_km2 < 20_000.);
    assert!(province_ctx.least_region_km2 < country_ctx.least_region_km2 * 0.5);
    assert!(local_ctx.least_region_km2 < province_ctx.least_region_km2 * 0.5);
}

#[test]
fn crossing_the_longitude_seam_keeps_the_terrain_profile_and_polar_land_has_no_end_coast() {
    use atlas_generation_v2::{
        continents::Landmass,
        geology::{Geology, Settings, Stage},
    };
    use atlas_map::{regions::rectangle, Id};
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(0., 0., 600_000., 300_000.);
    let polar = Geography {
        north: 90.,
        south: -90.,
        ..Default::default()
    };
    let settings = Settings {
        geography: Some(polar),
        ..Default::default()
    };
    let world = Stage {
        frame,
        footprint: None,
        parent: None,
        settings: &settings,
    }
    .generate(&k, &Geology::default(), None, plans::fixture)
    .unwrap()
    .checkpoint;
    let terrain = world.terrain().unwrap();
    let surface = terrain.evaluator(&k).unwrap();
    for j in 1..40 {
        let y = frame.3 * j as f64 / 40.;
        let west = surface.height([0.1, y], 500.).unwrap();
        let east = surface.height([frame.2 - 0.1, y], 500.).unwrap();
        assert!((west - east).abs() < 2., "seam at {y}: {west} vs {east}");
    }
    let mass = Landmass {
        id: Id::NIL,
        origin: Default::default(),
        pinned: true,
        geometry: rectangle(Bounds(30_000., 240_000., 90_000., 300_000.)),
        reaches: Vec::new(),
    };
    let coast = mass.coastline(&k, terrain.coordinates()).unwrap().unwrap();
    assert!((k.length(&coast).unwrap() - 180_000.).abs() < 1.);
}

#[path = "support/plans.rs"]
mod plans;
