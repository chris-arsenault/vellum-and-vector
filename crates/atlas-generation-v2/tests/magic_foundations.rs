use atlas_generation_v2::{
    continents::{Continents, Landmass},
    elevation::Terrain,
    landforms::Landforms,
    magic_foundations::{MagicSources, SourceBody, SourceControls, SourceKind, SourceRequest},
    scale::Geography,
    spatial::Graph,
    structure::{Corridor, Crust, Province, Structure},
};
use atlas_map::{
    regions::rectangle,
    spatial::{Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use atlas_spatial::geometry::NativeGeos;
use std::sync::Arc;

fn terrain() -> Terrain {
    let frame = Bounds(0., 0., 600_000., 300_000.);
    let continent = Bounds(100_000., 30_000., 260_000., 280_000.);
    let land = Arc::new(Landmass {
        id: Id::from_name("volcanic island"),
        geometry: rectangle(continent),
        origin: Default::default(),
        pinned: false,
        reaches: Vec::new(),
    });
    let rock = |name: &str, crust, b: Bounds, graph| {
        Arc::new(Province {
            id: Id::from_name(name),
            parent: land.id,
            geometry: rectangle(b),
            center: [(b.0 + b.2) / 2., (b.1 + b.3) / 2.],
            crust,
            bearing: 0.,
            length: b.2 - b.0,
            corridors: graph,
            pinned: false,
        })
    };
    let faults = Graph::drawn(
        land.id,
        &[[124_000., 180_000.], [236_000., 180_000.]],
        Corridor::Rift,
    )
    .unwrap();
    let provinces = vec![
        rock("continental rift", Crust::Volcanic, continent, faults),
        rock(
            "ocean floor",
            Crust::OceanBasalt,
            Bounds(325_000., 0., 575_000., 300_000.),
            Graph::default(),
        ),
    ];
    Terrain {
        earthworks: vec![],
        geography: Some(Geography {
            cylindrical: true,
            south: -85.,
            north: 85.,
            ..Default::default()
        }),
        sampling_metres: Some(900.),
        adaptive_multiplier: None,
        constructed: false,
        local: false,
        frame,
        footprint: None,
        wavelength: 300_000.,
        belt_width: None,
        seed: 372,
        roughness: 0.25,
        continents: Arc::new(Continents {
            land: vec![land],
            ..Default::default()
        }),
        structure: Arc::new(Structure {
            provinces,
            belts: vec![],
        }),
        forms: Arc::new(Landforms::default()),
        anchors: vec![],
        grades: vec![],
        ..Terrain::default()
    }
}
fn controls() -> SourceControls {
    SourceControls {
        fire: 10.,
        pressure: 10.,
        aurora: 10.,
        ray_bearing: Some(std::f64::consts::PI),
        ray_reach: 1.6,
        rarity: 0.,
        ..Default::default()
    }
}

#[test]
fn open_deep_water_founds_spaced_pressure_loci_with_uneven_rays_at_default_settings() {
    let k = NativeGeos::new(0.01).unwrap();
    let t = terrain();
    let (mut loci, mut arms) = (0, std::collections::BTreeSet::new());
    for seed in [3, 5, 7, 11, 13, 17] {
        let result =
            MagicSources::generate(&k, &t, seed, &SourceControls::default(), None).unwrap();
        let pressure: Vec<_> = result
            .records
            .iter()
            .filter(|s| s.body.kind() == SourceKind::PressureLocus)
            .collect();
        for (i, a) in pressure.iter().enumerate() {
            for b in &pressure[i + 1..] {
                let d = (a.origin[0] - b.origin[0]).hypot(a.origin[1] - b.origin[1]);
                assert!(d > 50_000., "loci {d} m apart");
            }
            if let Geometry::MultiLineString { coordinates } = &a.geometry {
                arms.insert(coordinates.len());
            }
        }
        loci += pressure.len();
    }
    assert!(loci >= 8, "{loci} pressure loci over six worlds");
    assert!(arms.len() > 1, "every locus sent {arms:?} rays");
}

#[test]
fn deep_rays_stay_in_water_and_land_veins_follow_a_fracture() {
    let k = NativeGeos::new(0.01).unwrap();
    let t = terrain();
    let result = MagicSources::generate(&k, &t, 11, &controls(), None).unwrap();
    let vein = result
        .records
        .iter()
        .find(|s| s.body.kind() == SourceKind::FireVein)
        .expect("vein above a continental fault");
    assert!(k
        .relation(
            &t.continents.land[0].geometry,
            &vein.geometry,
            Predicate::Covers
        )
        .unwrap());
    assert!(k.length(&vein.geometry).unwrap() > 20_000.);
    let pressure = result
        .records
        .iter()
        .find(|s| s.body.kind() == SourceKind::PressureLocus)
        .expect("deep ocean origin");
    assert!(!k
        .relation(
            &t.continents.land[0].geometry,
            &pressure.geometry,
            Predicate::Intersects
        )
        .unwrap());
    let center = pressure.origin;
    let rays = result.forcing();
    let convergence = rays.at(center, -2100.).unwrap();
    assert!(convergence.pressure_wake > 2.);
    assert_eq!(convergence.pressure_source, Some(pressure.id));
    assert!(rays.at(vein.origin, 250.).unwrap().pressure_wake < convergence.pressure_wake * 0.01);
    assert!(result.records.iter().all(|s| !matches!(
        s.body,
        SourceBody::Maintained { .. } | SourceBody::Tear { .. } | SourceBody::ChargedIce { .. }
    )));
}
#[test]
fn disabling_fire_keeps_pins_and_distant_requests_report_the_missing_medium() {
    let k = NativeGeos::new(0.01).unwrap();
    let t = terrain();
    let mut c = controls();
    let original = MagicSources::generate(&k, &t, 8, &c, None).unwrap();
    let vein = original
        .records
        .iter()
        .find(|s| s.body.kind() == SourceKind::FireVein)
        .unwrap()
        .clone();
    let deep = original
        .records
        .iter()
        .find(|s| s.body.kind() == SourceKind::PressureLocus)
        .unwrap();
    c.fire = 0.;
    c.pins = vec![vein.clone()];
    c.requests.push(SourceRequest {
        id: Id::from_name("landlocked pressure"),
        kind: SourceKind::PressureLocus,
        target: Geometry::Point {
            coordinates: Position::xy(170_000., 175_000.),
        },
        within_m: 250.,
        required: true,
        bearing: None,
    });
    let amended = MagicSources::generate(&k, &t, 8, &c, None).unwrap();
    assert!(amended.records.iter().any(|s| s.id == vein.id && s.pinned));
    assert!(amended
        .records
        .iter()
        .any(|s| s.id == deep.id && s.origin == deep.origin));
    assert!(amended
        .notices
        .iter()
        .any(|n| n.required && n.reason.contains("eligible")));
}
#[test]
fn region_recovers_an_exterior_ray_source_without_founding_a_new_locus() {
    let k = NativeGeos::new(0.01).unwrap();
    let parent = Arc::new(terrain());
    let c = controls();
    let original = MagicSources::generate(&k, &parent, 8, &c, None).unwrap();
    let source = original
        .records
        .iter()
        .find(|s| s.body.kind() == SourceKind::PressureLocus)
        .unwrap();
    let Geometry::MultiLineString { coordinates } = &source.geometry else {
        panic!("expected ocean rays")
    };
    let [x, y, _] = coordinates[0][3].coordinates();
    let mut t = (*parent).clone();
    t.frame = Bounds(x - 3000., y - 3000., x + 3000., y + 3000.);
    t.world_frame = Some(parent.world_frame());
    t.captured_parent =
        Some(Terrain::capture_parent(&k, &parent, t.frame, true, &Default::default()).unwrap());
    let child = MagicSources::generate(&k, &t, 57, &c, Some(&original)).unwrap();
    assert!(child
        .records
        .iter()
        .any(|s| s.id == source.id && s.origin == source.origin));
    let q = [x, y];
    let f = child.forcing().at(q, -500.).unwrap();
    assert_eq!(f.pressure_source, Some(source.id));
    assert!(f.pressure_upwelling > 0.1);
    assert!(child
        .records
        .iter()
        .filter(|s| s.body.kind() == SourceKind::PressureLocus)
        .all(|s| s.id == source.id));
}
