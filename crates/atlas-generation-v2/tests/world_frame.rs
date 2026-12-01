use atlas_generation_v2::{
    continents::{CoastControls, Continents},
    scale::{Geography, Projection, Quality, Scale, WorldFrame},
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{spatial::SpatialKernel, Bounds};

#[test]
fn detail_preserves_continental_interiors_and_shore_complexity() {
    let k = NativeGeos::new(0.01).unwrap();
    let frame = WorldFrame {
        bounds: Bounds(0., 0., 800_000., 450_000.),
        geography: Some(Geography::default()),
    };
    let world = |quality| {
        Continents::at_scale(
            &k,
            frame,
            42,
            &CoastControls::default(),
            &[],
            Scale { quality, level: 0 },
        )
        .unwrap()
    };
    let draft = world(Quality::Draft);
    for quality in [Quality::Standard, Quality::Fine] {
        let other = world(quality);
        for m in &draft.land {
            let p = &other
                .land
                .iter()
                .find(|p| p.id == m.id)
                .expect("landmass survives")
                .geometry;
            let area = k.area(&m.geometry).unwrap().max(k.area(p).unwrap());
            let overlap = k
                .intersection_areas(p, std::slice::from_ref(&m.geometry))
                .unwrap()[0];
            assert!(overlap > 0.95 * area, "overlap {}", overlap / area);
            let boundary = |g| k.length(&k.boundary(g).unwrap().unwrap()).unwrap();
            let perimeter = boundary(&m.geometry) / boundary(p);
            assert!(
                (0.90..1.10).contains(&perimeter),
                "shore length ratio {perimeter}"
            );
        }
    }
}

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
    let standard = Scale::default().child(6e11, 1, None);
    let fine = Scale::default().child(6e11, 1, Some(Quality::Fine));
    assert!((standard.cell_area(None) / 1e6 - 10.).abs() < 1e-6);
    assert!((standard.cell_area(None) / fine.cell_area(None) - 4.).abs() < 1e-6);
    let nested = fine.child(6e11, 2, None);
    assert!(nested.level >= fine.level + 2 && nested.spacing(None) < fine.spacing(None) / 6.);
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
    .generate(&k, &Geology::default(), None)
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
    };
    let coast = mass.coastline(&k, terrain.coordinates()).unwrap().unwrap();
    assert!((k.length(&coast).unwrap() - 180_000.).abs() < 1.);
}
