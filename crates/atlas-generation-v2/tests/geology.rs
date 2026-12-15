use atlas_generation_v2::{
    continents::CoastControls,
    geology::{amend_form, Geology, Settings, Stage},
    processes::ProcessId::{Elevation, LandformDefinitions},
    spatial::at,
};
use atlas_map::{Bounds, Id};
use atlas_spatial::geometry::NativeGeos;
use std::sync::Arc;

#[test]
fn irregular_regions_inherit_the_edge_profile_and_only_sample_the_requested_window() {
    use atlas_generation_v2::{spatial::Sample, surface::Surface};
    use atlas_map::{Position, RegionGeometry};
    let k = NativeGeos::new(0.001).unwrap();
    let settings = Settings::default();
    let frame = Bounds(0., 0., 600_000., 300_000.);
    let world = Stage {
        frame,
        parent: None,
        footprint: None,
        settings: &settings,
    }
    .generate(&k, &Geology::default(), None, plans::fixture)
    .unwrap()
    .checkpoint;
    let child_frame = Bounds(125_000., 60_000., 340_000., 235_000.);
    let (a, b) = (
        Position::xy(180_000., 60_000.),
        Position::xy(340_000., 190_000.),
    );
    let outline = RegionGeometry::Polygon(vec![vec![a, b, Position::xy(125_000., 235_000.), a]]);
    let region = Stage {
        frame: child_frame,
        parent: Some(&world),
        footprint: Some(&outline),
        settings: &settings,
    }
    .generate(&k, &Geology::default(), None, plans::fixture)
    .unwrap()
    .checkpoint;
    let child = region.terrain().unwrap().evaluator(&k).unwrap();
    let parent = world.terrain().unwrap().evaluator(&k).unwrap();
    let edge = [260_000., 125_000.];
    // The boundary interpolates the retained collar. Verify the source samples
    // independently at its grid points, where no interpolation is required.
    let collar = region.terrain().unwrap().baked_parent.as_ref().unwrap();
    for t in [0., 0.5, 1.] {
        let u = (t * f64::from(collar.cols - 1)).round() / f64::from(collar.cols - 1);
        let point = at(collar.bounds, u, 0.);
        assert!((collar.sample(point) - parent.height(point, 0.).unwrap()).abs() < 0.01);
    }
    assert!((child.height(edge, 500.).unwrap() - collar.sample(edge)).abs() < 0.01);
    let mut surface = Surface::new(child_frame, 500., 10.).unwrap();
    let window = Bounds(184_000., 140_000., 188_000., 144_000.);
    let now = std::time::Instant::now();
    child.fill(&mut surface, window, 500.).unwrap();
    let fill = now.elapsed();
    let points = (0..4096)
        .map(|i| at(window, (i % 64) as f64 / 63., (i / 64) as f64 / 63.))
        .collect::<Vec<_>>();
    let now = std::time::Instant::now();
    let samples = surface.bulk(&points, 500.).unwrap();
    let bulk = now.elapsed();
    assert!(samples.iter().all(Option::is_some));
    assert_eq!(samples[123], surface.sample(points[123], 500.).unwrap());
    assert_eq!(None, surface.sample([320_000., 170_000.], 500.).unwrap());
    let analytic = child.bulk(&points[..8], 500.).unwrap();
    assert_eq!(analytic[3], child.sample(points[3], 500.).unwrap());
    let (tiles, _, bytes) = surface.storage();
    assert!(tiles <= 4);
    println!("Region: {tiles} allocated tiles, {bytes} sample bytes, materialization {fill:?}, 4096 bulk point queries {bulk:?}");
}

#[test]
fn land_fraction_and_shape_amendments_reach_the_real_terrain() {
    let kernel = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 600_000., 300_000.);
    let mut settings = Settings {
        coasts: CoastControls {
            count: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    settings.landforms.density = 1.;
    let mut base = Geology::default();
    let make = |settings: &Settings, base: &Geology| {
        Stage {
            frame,
            footprint: None,
            parent: None,
            settings,
        }
        .generate(&kernel, base, None, plans::fixture)
        .unwrap()
    };
    let candidate = make(&settings, &base);
    base.accept(candidate).unwrap();
    let coast = base.land().unwrap().index(&kernel).unwrap();
    let dry = (0..100)
        .filter(|i| {
            coast
                .distance(at(
                    frame,
                    ((*i % 10) as f64 + 0.5) / 10.,
                    ((*i / 10) as f64 + 0.5) / 10.,
                ))
                .unwrap()
                > 0.
        })
        .count();
    assert!(dry > 5 && dry < 85, "{dry} of 100 sample points are land");
    let mut edited = base.branch();
    let mut form = (*base.forms().unwrap().forms[0]).clone();
    let original = form.height;
    form.height *= 2.;
    amend_form(
        &mut edited,
        form,
        atlas_generation_v2::geology::FormAmendment {
            producer: "test uplift",
            base: base.revision_id(LandformDefinitions).unwrap(),
            cause: Id::from_name("Raise this form"),
            instructions: Id::from_name("Revised instructions"),
        },
    )
    .unwrap();
    assert!(edited
        .checkpoint
        .origin_of(Elevation)
        .unwrap()
        .inputs
        .contains(&edited.checkpoint.revision_id(LandformDefinitions).unwrap()));
    assert_eq!(base.forms().unwrap().forms[0].height, original);
    settings.rolls[3] += 1;
    let rolled = make(&settings, &base);
    assert!(Arc::ptr_eq(
        base.forms().unwrap(),
        rolled.checkpoint.forms().unwrap()
    ));
    assert_ne!(
        base.revision_id(Elevation),
        rolled.checkpoint.revision_id(Elevation)
    );
    let empty = Settings {
        coasts: CoastControls {
            land_fraction: 0.,
            ..Default::default()
        },
        ..Default::default()
    };
    let ocean = make(&empty, &Geology::default());
    assert!(
        ocean
            .checkpoint
            .terrain()
            .unwrap()
            .evaluator(&kernel)
            .unwrap()
            .height(at(frame, 0.5, 0.5), 1000.)
            .unwrap()
            < -1000.
    );
}

#[path = "support/plans.rs"]
mod plans;
