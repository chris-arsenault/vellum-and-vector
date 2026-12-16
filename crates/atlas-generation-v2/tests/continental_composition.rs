use atlas_generation_v2::{
    continents::{CoastControls, Continents, Landmass},
    elevation::Terrain,
    landforms::{FormControls, Landforms, Shape},
    past::GreatCold,
    scale::{Quality, Scale, WorldFrame},
    spatial::{at, Graph},
    structure::{Corridor, Crust, Province, Structure, StructureControls},
};
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Id, Position};
use atlas_spatial::geometry::NativeGeos;
use std::sync::Arc;

fn mainland(bounds: Bounds) -> Continents {
    Continents {
        land: vec![Arc::new(Landmass {
            origin: Default::default(),
            id: Id::from_name("mainland"),
            geometry: rectangle(bounds),
            pinned: true,
            reaches: Vec::new(),
        })],
        ..Default::default()
    }
}

/// A world's land at Draft quality: these checks ask where land lies, not how its shores are cut.
fn drafted(k: &NativeGeos, bounds: Bounds, seed: u64, controls: &CoastControls) -> Continents {
    let world = WorldFrame {
        bounds,
        geography: None,
    };
    let scale = Scale {
        quality: Quality::Draft,
        ..Default::default()
    };
    let cold = GreatCold::default();
    Continents::at_scale(k, world, seed, controls, &[], scale, &cold).unwrap()
}

#[test]
fn size_distribution_changes_which_continent_dominates_the_world() {
    let k = NativeGeos::new(0.01).unwrap();
    let bounds = Bounds(0., 0., 800_000., 400_000.);
    let largest_share = |seed, variation| {
        let controls = CoastControls {
            size_variation: variation,
            ..Default::default()
        };
        let world = drafted(&k, bounds, seed, &controls);
        let areas: Vec<_> = world
            .land
            .iter()
            .map(|m| k.area(&m.geometry).unwrap())
            .collect();
        areas.iter().copied().fold(0., f64::max) / areas.iter().sum::<f64>()
    };
    let mut gain = 0.;
    for seed in [12, 42, 713, 844] {
        gain += largest_share(seed, 1.) - largest_share(seed, 0.);
    }
    assert!(
        gain / 4. > 0.14,
        "mean increase in largest continent share: {}",
        gain / 4.
    );
}

#[test]
fn changing_physical_extent_moves_land_at_the_same_relative_coordinates() {
    let k = NativeGeos::new(0.01).unwrap();
    let sample = |width| {
        let bounds = Bounds(0., 0., width, width / 2.);
        let world = drafted(&k, bounds, 42, &CoastControls::default());
        let points: Vec<_> = (0..32 * 16)
            .map(|i| {
                Position::XY(at(
                    bounds,
                    (f64::from(i % 32) + 0.5) / 32.,
                    (f64::from(i / 32) + 0.5) / 16.,
                ))
            })
            .collect();
        let mut dry = vec![false; points.len()];
        for land in world.land {
            for (d, inside) in dry
                .iter_mut()
                .zip(k.covers_points(&land.geometry, &points).unwrap())
            {
                *d |= inside;
            }
        }
        dry
    };
    let ordinary = sample(650_000.);
    let larger = sample(1_300_000.);
    let changed = ordinary.iter().zip(&larger).filter(|(a, b)| a != b).count();
    assert!(
        changed > ordinary.len() / 10,
        "{changed} sample sites changed land or water"
    );
}

#[test]
fn active_crust_places_arcs_near_the_shore_and_deformation_inside() {
    let k = NativeGeos::new(0.01).unwrap();
    let land = mainland(Bounds(0., 0., 1e6, 1e6));
    let coast = land.index(&k).unwrap();
    let crust = |activity| {
        Structure::world(
            &k,
            Bounds(0., 0., 1e6, 1e6),
            &land,
            61,
            StructureControls {
                activity,
                ..Default::default()
            },
        )
        .unwrap()
    };
    let quiet = crust(0.);
    let active = crust(1.);
    same_blocks(&k, &quiet, &active);
    assert!(quiet.provinces.iter().any(|p| p.crust == Crust::Shield));
    assert!(quiet.provinces.iter().all(|p| p.corridors.edges.is_empty()));
    let mut arc = Vec::new();
    let mut interior = Vec::new();
    for p in &active.provinces {
        for e in &p.corridors.edges {
            let depth = coast.distance(p.corridors.nodes[&e.to]).unwrap();
            if e.attribute == Corridor::Margin {
                assert_eq!(p.crust, Crust::Volcanic);
                arc.push(depth);
            } else {
                interior.push(depth);
            }
        }
    }
    assert!(!arc.is_empty() && arc.iter().all(|d| (0.0..100_000.).contains(d)));
    assert!(interior.iter().any(|d| *d > 200_000.));
}

#[test]
fn deep_water_has_offset_crests_transform_cuts_and_quiet_floor() {
    use atlas_generation_v2::structure::BeltKind;
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 2_000_000., 1_000_000.);
    let land = Arc::new(Continents {
        land: vec![],
        ..Default::default()
    });
    let rock = Arc::new(
        Structure::world(
            &k,
            frame,
            &land,
            42,
            StructureControls {
                activity: 1.,
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let transform = rock
        .belts
        .iter()
        .find(|b| b.kind == BeltKind::Transform)
        .unwrap();
    let crests: Vec<_> = rock
        .belts
        .iter()
        .filter(|b| b.kind == BeltKind::SpreadingRidge)
        .collect();
    for endpoint in &transform.axis {
        assert!(crests.iter().any(|ridge| ridge
            .axis
            .iter()
            .any(|q| (q[0] - endpoint[0]).hypot(q[1] - endpoint[1]) < 1.)));
    }
    let forms = Arc::new(Landforms::world(&k, &rock, 31, FormControls::default(), &[]).unwrap());
    let terrain = Terrain {
        earthworks: vec![],
        geography: None,
        sampling_metres: None,
        adaptive_multiplier: None,
        constructed: true,
        local: false,
        frame,
        footprint: None,
        wavelength: 500_000.,
        belt_width: Some(45_000.),
        seed: 7,
        roughness: 0.35,
        continents: land,
        structure: rock.clone(),
        forms,
        grades: vec![],
        anchors: vec![],
        ..Terrain::default()
    };
    let surface = terrain.evaluator(&k).unwrap();
    let ridge = crests.iter().max_by_key(|b| b.axis.len()).unwrap();
    let p = ridge.axis[ridge.axis.len() / 2];
    let axial = surface.height(p, 2_000.).unwrap();
    let plain = surface.height([p[0], 50_000.], 2_000.).unwrap();
    assert!(
        axial < 0. && axial > plain + 600.,
        "crest {axial}, plain {plain}"
    );
}

#[test]
fn a_platform_and_an_impact_have_distinct_interior_sections() {
    use atlas_generation_v2::landforms::Framework;
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 1e6, 1e6);
    let land = Arc::new(mainland(frame));
    let id = Id::from_name("quiet platform");
    let outline = rectangle(Bounds(150_000., 150_000., 850_000., 850_000.));
    let p = Province {
        id,
        parent: land.land[0].id,
        geometry: outline,
        pinned: false,
        center: [500_000., 500_000.],
        crust: Crust::Shield,
        bearing: 0.,
        length: 300_000.,
        corridors: Graph::default(),
    };
    let rock = Arc::new(Structure {
        provinces: vec![Arc::new(p)],
        belts: vec![],
    });
    let mut platform = None;
    let mut impact = None;
    for seed in 0..70 {
        let controls = FormControls {
            rarity: 1.,
            density: 1.,
            ..Default::default()
        };
        let mut forms = Landforms::world(&k, &rock, seed, controls, &[]).unwrap();
        let scale =
            atlas_generation_v2::scale::ScaleContext::from_lengths(frame, 2_000., 1, false, true);
        forms
            .resolve_impacts(atlas_generation_v2::landforms::ImpactContext {
                kernel: &k,
                structure: &rock,
                coasts: None,
                boundary: None,
                parent: None,
                scale,
                seed,
                controls,
                has_parent: false,
            })
            .unwrap();
        for f in forms.forms {
            match (&f.framework, f.kind) {
                (Some(Framework::Platform { .. }), Shape::Plateau) => platform = Some(f),
                (Some(Framework::Impact { .. }), Shape::Crater) => impact = Some(f),
                _ => (),
            }
        }
        if platform.is_some() && impact.is_some() {
            break;
        }
    }
    let table = platform.unwrap();
    let crater = impact.unwrap();
    let build = |f| Terrain {
        earthworks: vec![],
        geography: None,
        sampling_metres: None,
        adaptive_multiplier: None,
        constructed: true,
        local: false,
        frame,
        footprint: None,
        wavelength: 480_000.,
        belt_width: Some(36_000.),
        seed: 5,
        roughness: 0.8,
        continents: land.clone(),
        structure: rock.clone(),
        forms: Arc::new(Landforms {
            forms: vec![f],
            ..Default::default()
        }),
        grades: vec![],
        anchors: vec![],
        ..Terrain::default()
    };
    let terrain = build(table.clone());
    let surface = terrain.evaluator(&k).unwrap();
    let on_table = surface.height([500_000., 500_000.], 1_000.).unwrap();
    assert!(on_table > surface.height([110_000., 500_000.], 1_000.).unwrap() + 400.);
    assert!((on_table - surface.height([500_000., 650_000.], 1_000.).unwrap()).abs() < 15.);
    let mut basin = (*table).clone();
    basin.kind = Shape::Basin;
    let set_fill = |f: &mut atlas_generation_v2::landforms::Form, v| {
        if let Some(Framework::Platform { fill_metres, .. }) = &mut f.framework {
            *fill_metres = v;
        }
    };
    set_fill(&mut basin, 120.);
    let low = build(Arc::new(basin.clone()));
    set_fill(&mut basin, 260.);
    let high = build(Arc::new(basin));
    let difference = |p| {
        high.evaluator(&k).unwrap().height(p, 1_000.).unwrap()
            - low.evaluator(&k).unwrap().height(p, 1_000.).unwrap()
    };
    assert!(difference([500_000., 500_000.]) > 130.);
    assert!(difference([120_000., 500_000.]).abs() < 1.);
    let index = crater.ridges.index();
    let along = |r: f64| {
        [
            crater.center[0] + r * crater.length * crater.bearing.cos(),
            crater.center[1] + r * crater.length * crater.bearing.sin(),
        ]
    };
    let rim = crater.contribution(along(0.64), &index);
    let bed = crater.contribution(along(0.27), &index);
    assert!(rim > 0. && bed < 0. && rim - bed > crater.height * 0.2);
}

#[test]
fn the_same_bent_trace_produces_a_range_or_a_rift_floor_and_changes_offshore_depth() {
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 1e6, 1e6);
    let coast = Bounds(0., 0., 750_000., 1e6);
    let land = Arc::new(mainland(coast));
    let path = [
        [725_000., 350_000.],
        [699_000., 440_000.],
        [725_000., 540_000.],
    ];
    let controls = FormControls {
        density: 1.,
        branching: 0,
        ..Default::default()
    };
    let build = |kind| {
        let p = Province {
            id: Id::from_name("belt"),
            pinned: false,
            parent: land.land[0].id,
            geometry: rectangle(coast),
            center: [500_000., 500_000.],
            bearing: 0.,
            length: 90_000.,
            crust: Crust::Volcanic,
            corridors: Graph::drawn(Id::from_name("axis"), &path, kind).unwrap(),
        };
        let rock = Arc::new(Structure {
            belts: vec![],
            provinces: vec![Arc::new(p)],
        });
        let forms = Arc::new(Landforms::world(&k, &rock, 17, controls, &[]).unwrap());
        Terrain {
            earthworks: vec![],
            geography: None,
            sampling_metres: None,
            adaptive_multiplier: None,
            constructed: true,
            local: false,
            frame,
            footprint: None,
            wavelength: 550_000.,
            belt_width: Some(45_000.),
            seed: 81,
            roughness: 0.55,
            continents: land.clone(),
            structure: rock,
            forms,
            grades: vec![],
            anchors: vec![],
            ..Terrain::default()
        }
    };
    let arc = build(Corridor::Margin);
    let rift = build(Corridor::Rift);
    let suture = build(Corridor::Suture);
    let primary = |terrain: &Terrain, shape| {
        let form = terrain
            .forms
            .forms
            .iter()
            .find(|f| f.kind == shape)
            .unwrap();
        assert!(path
            .iter()
            .all(|p| form.ridges.nodes.values().any(|q| q == p)));
    };
    primary(&suture, Shape::Range);
    primary(&rift, Shape::Valley);
    assert!(arc
        .forms
        .forms
        .iter()
        .any(|f| matches!(f.kind, Shape::Volcano | Shape::Caldera)));
    assert!(rift.forms.forms.iter().any(|f| f.kind == Shape::Basin));
    let collision = suture.evaluator(&k).unwrap();
    let extensional = rift.evaluator(&k).unwrap();
    assert!(
        collision.height(path[1], 500.).unwrap()
            > extensional.height(path[1], 500.).unwrap() + 500.
    );
    let offshore = [795_000., 540_000.];
    assert!(
        arc.evaluator(&k).unwrap().height(offshore, 500.).unwrap() + 500.
            < extensional.height(offshore, 500.).unwrap()
    );

    // A retained terrain from before belt relief stores only its coastal profile.
    let mut saved = serde_json::to_value(&arc).unwrap();
    saved.as_object_mut().unwrap().remove("belt_width");
    let previous: Terrain = serde_json::from_value(saved).unwrap();
    let depth = previous
        .evaluator(&k)
        .unwrap()
        .height(offshore, 500.)
        .unwrap();
    assert!(
        (-700.0..-200.).contains(&depth),
        "retained shelf depth: {depth} metres"
    );
    assert!(arc.evaluator(&k).unwrap().height(offshore, 500.).unwrap() < depth - 500.);
}

fn same_blocks(k: &NativeGeos, quiet: &Structure, active: &Structure) {
    // The same connected blocks exist before a reach is selected for deformation.
    for block in &quiet.provinces {
        let same = active.provinces.iter().find(|p| p.id == block.id).unwrap();
        assert!(atlas_map::regions::contains_outline(&block.geometry, &same.geometry, k).unwrap());
    }
}

#[test]
fn shelf_fragments_share_shallow_ground_while_an_oceanic_track_crosses_deep_water() {
    use atlas_generation_v2::continents::LandOrigin;
    use atlas_generation_v2::structure::BeltKind;
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 2e6, 1e6);
    let mut land = mainland(Bounds(100_000., 230_000., 600_000., 770_000.));
    let parent = land.land[0].id;
    let island = |name, origin, b| {
        Arc::new(Landmass {
            id: Id::from_name(name),
            origin,
            geometry: rectangle(b),
            pinned: false,
            reaches: Vec::new(),
        })
    };
    land.land.push(island(
        "shelf fragment",
        LandOrigin::ShelfChain { mainland: parent },
        Bounds(675_000., 470_000., 710_000., 530_000.),
    ));
    let track = vec![
        [1_500_000., 470_000.],
        [1_590_000., 500_000.],
        [1_650_000., 530_000.],
    ];
    land.land.push(island(
        "oceanic head",
        LandOrigin::OceanicIsland {
            track: track.clone(),
            radius: 27_000.,
        },
        Bounds(1_470_000., 440_000., 1_530_000., 500_000.),
    ));
    let rock = Structure::world(
        &k,
        frame,
        &land,
        85,
        StructureControls {
            activity: 0.,
            ..Default::default()
        },
    )
    .unwrap();
    let material = |p| {
        rock.provinces
            .iter()
            .find(|r| k.covers_points(&r.geometry, &[Position::XY(p)]).unwrap()[0])
            .unwrap()
            .crust
    };
    // Sample on the line between the sections closest to one another.
    let (a, b) = (
        k.nearest_points(&land.land[1].geometry, &land.land[0].geometry)
            .unwrap()[0],
        k.nearest_points(&land.land[1].geometry, &land.land[0].geometry)
            .unwrap()[1],
    );
    let [ax, ay, _] = a.coordinates();
    let [bx, by, _] = b.coordinates();
    assert_eq!(
        material([(ax + bx) / 2., (ay + by) / 2.]),
        Crust::ShelfSediment
    );
    assert_eq!(material([1_150_000., 500_000.]), Crust::OceanBasalt);
    let continuation = rock
        .belts
        .iter()
        .find(|b| b.kind == BeltKind::OceanicTrack)
        .unwrap();
    assert!(continuation
        .axis
        .iter()
        .any(|p| land.index(&k).unwrap().distance(*p).unwrap() < -40_000.));
}
