use atlas_generation_v2::{
    continents::Landmass,
    elevation::HeightAnchor,
    geology::{Geology, Instructions, LocalScale, Settings, Stage},
    landforms::{FormControls, Shape},
    processes::ProcessId::{Elevation, GeologicalProvinces, LandformDefinitions, LandmassTopology},
};
use atlas_map::{regions::rectangle, Bounds, Id, MapRef};
use atlas_publication::profile::HexSize;
use atlas_spatial::geometry::NativeGeos;
use std::sync::Arc;

fn interior_exposure(f: &atlas_generation_v2::landforms::Form) -> bool {
    matches!(f.kind, Shape::Ledge | Shape::Outcrop)
        && f.center[0].abs().max(f.center[1].abs()) < 140.
        && f.center[0].hypot(f.center[1]) > 20.
}
fn check_local_owners(child: &Geology, parent: &Geology) {
    for key in [LandmassTopology, GeologicalProvinces] {
        assert!(Arc::ptr_eq(
            child.revision(key).unwrap(),
            parent.revision(key).unwrap()
        ));
    }
    let strategy = |key| &child.revision(key).unwrap().origin.strategy;
    assert_eq!(strategy(LandformDefinitions), "local-landforms");
    assert_eq!(strategy(Elevation), "local-terrain");
}
#[test]
fn local_exposures_respond_to_substrate_and_add_to_the_accepted_surface() {
    let k = NativeGeos::new(0.001).unwrap();
    let frame = Bounds(-2000., -2000., 2000., 2000.);
    let land = Arc::new(Landmass {
        origin: Default::default(),
        id: Id::from_name("island"),
        geometry: rectangle(frame),
        pinned: true,
        reaches: Vec::new(),
    });
    let settings = Settings {
        instructions: Instructions {
            adopted_coasts: Some(MapRef {
                map_id: land.id,
                revision: Id::NIL,
            }),
            land: vec![land],
            heights: vec![HeightAnchor {
                id: Id::from_name("crossing"),
                point: [0., 0.],
                radius: 15.,
                height: 120.,
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    let parent = Stage {
        frame,
        parent: None,
        footprint: None,
        settings: &settings,
    }
    .generate(&k, &Geology::default(), None, plans::fixture)
    .unwrap()
    .checkpoint;
    let ground = parent.terrain().unwrap().evaluator(&k).unwrap();
    let local_frame = Bounds(-180., -180., 180., 180.);
    let run = |s: &Settings, previous: &Geology, old: Option<&Settings>| {
        Stage {
            frame: local_frame,
            parent: Some(&parent),
            footprint: None,
            settings: s,
        }
        .generate(&k, previous, old, plans::fixture)
        .unwrap()
        .checkpoint
    };
    let mut positions = vec![];
    for (i, level) in [
        LocalScale::City,
        LocalScale::Street {
            hex_size: HexSize::ThreeMetres,
        },
        LocalScale::Ground {
            hex_size: HexSize::TenMetres,
        },
    ]
    .into_iter()
    .enumerate()
    {
        let s = Settings {
            local: Some(level),
            seed: i as i32,
            landforms: FormControls {
                density: 1.,
                prominence: 4.,
                ..Default::default()
            },
            roughness: 0.,
            ..Default::default()
        };
        let child = run(&s, &Geology::default(), None);
        check_local_owners(&child, &parent);
        let features = &child.forms().unwrap().forms;
        let form = features.iter().find(|f| interior_exposure(f)).unwrap();
        positions.push(form.center);
        let eval = child.terrain().unwrap().evaluator(&k).unwrap();
        assert!(
            eval.height(form.center, 0.5).unwrap() - ground.height(form.center, 0.5).unwrap() > 0.1
        );
        assert!((eval.height([0., 0.], 0.5).unwrap() - 120.).abs() < 0.01);
        assert!(
            (eval.height([-180., 2.], 0.5).unwrap() - ground.height([-180., 2.], 0.5).unwrap())
                .abs()
                < 0.01
        );
        let mut varied = s.clone();
        varied.rolls[3] += 1;
        varied.roughness = 1.;
        let rerolled = run(&varied, &child, Some(&s));
        assert!(Arc::ptr_eq(
            rerolled.revision(LandformDefinitions).unwrap(),
            child.revision(LandformDefinitions).unwrap()
        ));
        let fine = rerolled.terrain().unwrap().evaluator(&k).unwrap();
        assert!((30..60).any(|x| {
            let p = [f64::from(x), 35.];
            (fine.height(p, 0.5).unwrap() - eval.height(p, 0.5).unwrap()).abs() > 0.05
        }));
        let mut bare = s.clone();
        bare.landforms.density = 0.;
        let bare = run(&bare, &child, Some(&s));
        assert!(bare
            .forms()
            .unwrap()
            .forms
            .iter()
            .all(|f| !matches!(f.kind, Shape::Ledge | Shape::Outcrop)));
        assert!(
            (bare
                .terrain()
                .unwrap()
                .evaluator(&k)
                .unwrap()
                .height(form.center, 0.5)
                .unwrap()
                - ground.height(form.center, 0.5).unwrap())
            .abs()
                < 0.01
        );
    }
    assert!(positions.windows(2).all(|p| p[0] != p[1]));
}

#[path = "support/plans.rs"]
mod plans;
