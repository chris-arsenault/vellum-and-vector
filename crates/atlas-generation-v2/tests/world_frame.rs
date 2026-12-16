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

/// What a map shows follows from its extent and quality alone: not from how many maps lie
/// between it and the world, and not from the mesh its solvers happen to use.
#[test]
fn what_a_map_shows_follows_its_extent_at_every_scale() {
    use atlas_generation_v2::{
        geology::LocalScale,
        scale::{ScaleBand, ScaleContext},
    };
    let map = |km: [f64; 2]| Bounds(0., 0., km[0] * 1e3, km[1] * 1e3);
    let ladder = [
        (ScaleBand::World, [6_000., 3_000.]),
        (ScaleBand::Country, [1_000., 720.]),
        (ScaleBand::Province, [200., 150.]),
        (ScaleBand::Local, [40., 30.]),
        (ScaleBand::City, [10., 8.]),
    ];
    let context = |scale: Scale, (band, km): (ScaleBand, [f64; 2])| {
        ScaleContext::of(
            map(km),
            scale,
            (band == ScaleBand::City).then_some(LocalScale::City),
            band != ScaleBand::World,
            None,
        )
    };
    let mut stepped = Scale::default();
    let mut coarser: Option<ScaleContext> = None;
    for rung in ladder {
        let (band, km) = rung;
        let shown = context(stepped, rung);
        assert_eq!(shown.band, band);
        // The same share of every map, so each finer map shows features its parent cannot.
        let share = shown.resolve_m / (km[0] * km[1] * 1e6).sqrt();
        assert!((share - 1. / 300.).abs() < 1e-9, "{band:?} shows {share}");
        assert!(shown.detail_m <= shown.resolve_m);
        if let Some(parent) = coarser {
            assert!(shown.resolve_m < parent.resolve_m && shown.detail_m < parent.detail_m);
        }
        // Reached straight from the world it shows what it shows reached one map at a time.
        if band != ScaleBand::World {
            let direct = Scale::default().child(km[0] * km[1] * 1e6, 1, None);
            assert_eq!(context(direct, rung).resolve_m, shown.resolve_m);
            assert_eq!(context(direct, rung).detail_m, shown.detail_m);
        }
        let finer = Scale {
            quality: Quality::Fine,
            ..stepped
        };
        assert!(context(finer, rung).resolve_m < shown.resolve_m);
        coarser = Some(shown);
        stepped = stepped.child(km[0] * km[1] * 1e6 / 25., 1, None);
    }
}

#[test]
fn a_finer_quality_spends_more_mesh_stations() {
    let ground = Bounds(0., 0., 1_000_000., 720_000.);
    let step = |quality| {
        Scale::default()
            .child(7.2e11, 1, Some(quality))
            .measures(ground, None)
            .step_m
    };
    assert!(step(Quality::Fine) < step(Quality::Standard));
    assert!(step(Quality::Standard) < step(Quality::Draft));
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
        scale: Scale {
            quality: Quality::Draft,
            ..Default::default()
        },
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
