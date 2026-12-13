use super::*;
use crate::{
    forming::Edge,
    landforms::Shape,
    scale::{Quality, Scale, ScaleContext},
    store::MemoryStore,
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use atlas_publication::identity::Lineage;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct TestDomain {
    power: f64,
}

fn test_scale(frame: Bounds, regional: bool) -> ScaleContext {
    ScaleContext::of(
        frame,
        Scale {
            quality: Quality::Standard,
            level: if regional { 2 } else { 0 },
            adaptive: None,
        },
        None,
        regional,
        None,
    )
}

#[test]
fn subject_set_persists_in_bytestore_and_slices_off_map_influence_and_body() {
    let volcano_id = Id::from_name("off-map-volcano");
    let summit = Geometry::Point {
        coordinates: Position::XY([-12_000., 0.]),
    };
    let apron = Geometry::Polygon {
        coordinates: vec![vec![
            Position::XY([-22_000., -10_000.]),
            Position::XY([-22_000., 10_000.]),
            Position::XY([4_000., 10_000.]),
            Position::XY([4_000., -10_000.]),
            Position::XY([-22_000., -10_000.]),
        ]],
    };
    let roles = RoleSet::default()
        .with_locus([-12_000., 0.], 1_000.)
        .with_body(Body::new(apron, 13_000.).with_parent_baked(true))
        .with_influence(Influence::new([-12_000., 0.], 28_000., 0.9));
    let subject =
        Subject::new(volcano_id, "volcano", summit, TestDomain { power: 95. }).with_roles(roles);

    let store = std::sync::Arc::new(MemoryStore::default());
    let set = SubjectSet::from_subjects(vec![subject]);
    set.write_to(store.as_ref(), "test/volcanoes").unwrap();

    // Child window sits wholly east of the summit (`x = -12_000`) and east of the apron (`x = 4_000`),
    // but inside the 28 km geothermal `Influence` (`reaches x = +16_000`).
    let child_frame = Bounds(6_000., -5_000., 20_000., 5_000.);
    let sliced =
        SubjectSet::<TestDomain>::load_from(store, "test/volcanoes", Some(child_frame)).unwrap();
    assert_eq!(sliced.len(), 1);
    let captured = sliced.get(volcano_id).unwrap().unwrap();
    assert!(captured.roles.body.as_ref().unwrap().parent_baked);
    assert!(captured.roles.influences[0].weight_at([8_000., 0.]) > 0.1);
}

#[test]
fn refine_subjects_preserves_place_id_within_slack_reprojects_meanders_and_discounts_whole_population(
) {
    let k = NativeGeos::new(0.01).unwrap();
    let river_id = Id::from_name("great-river");
    let falls_id = Id::from_name("southmere-falls");
    let belt_id = Id::from_name("volcanic-belt");

    // Parent waterfall sits on a straight chord at (5_000, 0) with 1_200 m slack.
    let parent_falls = Subject::new(
        falls_id,
        "waterfall",
        Geometry::Point {
            coordinates: Position::XY([5_000., 0.]),
        },
        TestDomain { power: 40. },
    )
    .with_anchor(CarrierAnchor::course_point(river_id, 0.5))
    .with_slack(1_200.);

    // Parent distribution with WholePopulation budget = 100 covering the whole frame.
    let belt_poly = atlas_map::regions::rectangle(Bounds(0., -5_000., 12_000., 5_000.));
    let parent_belt = Subject::new(
        belt_id,
        "volcanic-field",
        belt_poly.clone(),
        TestDomain { power: 100. },
    )
    .with_roles(RoleSet::default().with_distribution(DistributionRole {
        support: belt_poly,
        characteristic_spacing_m: 3_000.,
        accounting: PopulationAccounting::WholePopulation,
        total_budget: 100.,
    }));

    let parent_set = SubjectSet::from_subjects(vec![parent_falls, parent_belt]);

    // Child river meanders south to y = -350 at x = 5_000, and has a stronger distant drop at x = 9_500.
    let child_river = Geometry::LineString {
        coordinates: vec![
            Position::XY([0., 0.]),
            Position::XY([5_000., -350.]),
            Position::XY([10_000., 0.]),
        ],
    };
    let near_cand = Candidate {
        kind: "waterfall".into(),
        cause_id: river_id,
        geometry: Geometry::Point {
            coordinates: Position::XY([5_150., -340.]),
        },
        anchor: CarrierAnchor::course_point(river_id, 0.51),
        roles: RoleSet::default().with_locus([5_150., -340.], 120.),
        salience: Salience::Landmark,
        decomposable: false,
        magnitude: 38.,
        clearance_m: 1_000.,
        domain: TestDomain { power: 38. },
    };
    let distant_bigger_cand = Candidate {
        kind: "waterfall".into(),
        cause_id: river_id,
        geometry: Geometry::Point {
            coordinates: Position::XY([9_500., -18.]),
        },
        anchor: CarrierAnchor::course_point(river_id, 0.95),
        roles: RoleSet::default().with_locus([9_500., -18.], 120.),
        salience: Salience::Landmark,
        decomposable: false,
        magnitude: 75.,
        clearance_m: 1_000.,
        domain: TestDomain { power: 75. },
    };

    let frame = Bounds(0., -5_000., 12_000., 5_000.);
    let course_lookup = |cid: Id| (cid == river_id).then(|| child_river.clone());
    let spec = ProgressiveSpec {
        lineage: Lineage::of_world(11).refined(b"province"),
        scale: test_scale(frame, true),
        tag: "cascade",
        carriers: CarrierLookup {
            course: Some(&course_lookup),
            body: None,
        },
        landmark_magnitude: 25.,
        discovery_floor: 15.,
        course_pad_frac: 0.04,
        merge_domain: None,
        retained_magnitude: None,
        decompose: None,
    };

    let out = refine_subjects(
        &k,
        Some(&parent_set),
        Vec::new(),
        vec![near_cand, distant_bigger_cand],
        &spec,
    )
    .unwrap();

    // Inherited falls kept its place_id near (5_150, -340) instead of teleporting to x = 9_500,
    // and the distant drop was discovered as a second distinct waterfall!
    let kept = out
        .records
        .iter()
        .find(|r| r.subject.place_id == falls_id)
        .expect("inherited waterfall preserved");
    assert!((kept.subject.locus_point()[0] - 5_150.).abs() < 1.);
    assert!((kept.subject.locus_point()[1] - (-340.)).abs() < 1.);
    assert!(
        out.records
            .iter()
            .filter(|r| r.subject.kind == "waterfall")
            .count()
            == 2
    );
    assert_eq!(out.distribution_remainders, vec![(belt_id, 62.)]);
}

#[test]
fn organizers_and_shapers_satisfy_core_geometric_contracts() {
    let k = NativeGeos::new(0.01).unwrap();

    // 1. Anisotropic fracture network organizer allows close along-strike vents while blocking close cross-strike peers.
    let seg_a = NetworkSegment {
        id: Id::from_name("fissure-a"),
        points: vec![[0., 0.], [6_000., 0.]],
        weight: 1.0,
    };
    let seg_b = NetworkSegment {
        id: Id::from_name("fissure-parallel"),
        points: vec![[0., 400.], [6_000., 400.]],
        weight: 0.9,
    };
    let net_out = organize_on_network(
        &[seg_a, seg_b],
        &Occupied::new(),
        &NetworkOrganizeSpec {
            seed: 42,
            purpose: "flank vents",
            sample_step_m: 300.,
            along_strike_spacing_m: 900.,
            cross_strike_spacing_m: 1_500.,
            junction_boost: 0.4,
            min_score: 0.3,
        },
        &|_, _| Ok(0.8),
    )
    .unwrap();
    assert!(net_out.sites.len() >= 4);
    assert!(
        net_out.sites.iter().all(|s| s.point[1].abs() < 1.),
        "anisotropic cross-strike exclusion must suppress parallel 400 m fissure while allowing 900 m along-strike chain"
    );

    // 2. Modulated corridor shaper enforces exact total width (not 2x half-width!) and splits
    //    transverse crests cleanly around mid-corridor islands.
    let river = Geometry::LineString {
        coordinates: vec![Position::XY([0., 0.]), Position::XY([600., 0.])],
    };
    let plain_corridor = shape_modulated_corridor(
        &k,
        &river,
        &|_, _| 72.,
        &[],
        &Edge::still(7, "plain corridor", 8.),
    )
    .unwrap()
    .unwrap();
    let plain_area = k.area(&plain_corridor).unwrap();
    assert!(
        (38_000.0..=52_000.0).contains(&plain_area),
        "600 m x 72 m corridor must have ~43,200 m^2 area (catching 2x half-width bugs), got {plain_area}"
    );

    let mods = [
        CorridorModulation::Pinch {
            along_m: 300.,
            span_m: 90.,
            width_share: 0.78,
        },
        CorridorModulation::Flare {
            along_m: 320.,
            length_m: 140.,
            flare_width_m: 110.,
            asymmetry: 0.2,
        },
        CorridorModulation::Island {
            center: [300., 0.],
            length_m: 55.,
            width_m: 22.,
            bearing_rad: 0.,
        },
    ];
    let surface = shape_modulated_corridor(
        &k,
        &river,
        &|_, _| 72.,
        &mods,
        &Edge::still(7, "test corridor", 8.),
    )
    .unwrap()
    .unwrap();
    let crest =
        articulate_transverse_crest(&k, [300., 0.], [1., 0.], 72., 6., Some(&surface)).unwrap();
    assert!(
        matches!(crest, Geometry::MultiLineString { .. }),
        "mid-corridor island must split articulated transverse crest into MultiLineString arms"
    );

    // 3. Asymmetric transverse scarp holds upper bench, drops sharply across the brink, and opens
    //    monotonically downhill through its 5-tier graded lower canyon mouth (no closed dam!).
    let scarp = carve_transverse_scarp(TransverseScarpProfile {
        crest_center: [300., 0.],
        downslope_dir: [1., 0.],
        corridor_width_m: 50.,
        drop_m: 24.,
        base_incision_m: 12.,
        rim_competence: 0.85,
        recession_length_m: 480.,
    });
    assert!(scarp.evaluate([290., 0.]) >= 0.);
    assert!(scarp.evaluate([335., 0.]) < -15.);

    let valley_axis = Geometry::LineString {
        coordinates: vec![Position::XY([0., 0.]), Position::XY([1_000., 0.])],
    };
    let valley = carve_valley_corridor(
        valley_axis,
        ValleyProfile {
            channel_width_m: 50.,
            valley_half_width_m: 160.,
            incision_depth_m: 12.,
            floor_flat_share: 0.45,
            wall_steepness: 0.65,
        },
    );
    let mut pieces = valley
        .earthwork_pieces(&k, &Edge::still(9, "test valley", 8.))
        .unwrap();
    pieces.extend(scarp.earthwork_pieces());
    let amendments: Vec<crate::hydrology::Amendment> = pieces
        .into_iter()
        .map(|p| {
            let support = k.buffer(&p.axis, p.radius_m).unwrap().unwrap();
            crate::hydrology::Amendment {
                cause: Id::from_name("test-scarp"),
                kind: crate::hydrology::Earthwork::ChannelBed,
                axis: p.axis,
                support,
                radius_m: p.radius_m,
                displacement_m: p.displacement_m,
            }
        })
        .collect();
    let works = crate::hydrology::Earthworks::new(&k, &amendments).unwrap();
    let macro_h = |x: f64| 200. - 0.055 * (x - 300.);
    let eff_h = |x: f64| macro_h(x) + works.displacement([x, 0.]).unwrap();
    assert!(
        eff_h(270.) - eff_h(330.) > 24.,
        "transverse scarp must drop sharply across brink: up={}, down={}",
        eff_h(270.),
        eff_h(330.)
    );
    let mut prev_h = eff_h(330.);
    for step in 1..=26 {
        let x = 330. + (step as f64) * 20.;
        let h = eff_h(x);
        assert!(
            h <= prev_h + 1.5,
            "graded lower canyon mouth must open downhill without closed dam wall at x={x}: {h} > {prev_h}"
        );
        prev_h = h.min(prev_h);
    }

    let baked_edifice = sculpt_edifice_form(&EdificeProfile {
        id: Id::from_name("baked-volcano"),
        center: [0., 0.],
        kind: Shape::Volcano,
        radius_m: 8_000.,
        elongation: 1.1,
        height_m: 2_200.,
        bearing_rad: 0.,
        asymmetry: 0.,
        flat_floor_share: 0.1,
        wall_steepness: 0.6,
        polarity: 1.0,
        last_eruption_years: 500.,
        pinned: false,
        parent_baked: true,
    })
    .unwrap();
    assert!(
        baked_edifice.is_none(),
        "parent_baked volcano must not re-apply macro relief over BakedParent"
    );
}

#[test]
fn compositional_locus_realizer_and_profile_stretch_decomposer_produce_non_uniform_assemblies() {
    let k = NativeGeos::new(0.01).unwrap();
    let course = Geometry::LineString {
        coordinates: vec![Position::XY([0., 0.]), Position::XY([1_000., 0.])],
    };

    // 1. Multi-tier travertine assembly: stepped rimstone terraces + upstream ponded sill +
    //    stepped benches + dammed lower tarn pool (zero recession gorge!).
    let travertine_asm = LocusAssembly {
        planform: PlanformOp::SteppedTiers {
            min_tiers: 3,
            max_tiers: 4,
            spacing_per_width: 0.9,
            bow_per_width: 0.12,
        },
        split: SplitOp::UpstreamImpoundment {
            length_per_width: 2.2,
            width_mult: 1.5,
            sill_rise_share: 0.10,
            depression_share: 0.25,
        },
        deform: DeformOp::SteppedBenches {
            bench_span_per_width: 3.0,
            bench_span_per_drop: 1.8,
            incision_share: 0.85,
        },
        toe: ToeOp::DammedLowerPool {
            length_per_width: 2.6,
            width_mult: 1.55,
            depression_share: 0.22,
            sill_rise_share: 0.12,
        },
    };
    let spec = CorridorLocusSpec {
        seed: 77,
        place_id: Id::from_name("travertine-cascades"),
        course: &course,
        course_len_m: 1_000.,
        frac: 0.45,
        locus_point: [450., 0.],
        corridor_width_m: 36.,
        relief_m: 18.,
        base_incision_m: 5.,
        rim_competence: 0.65,
        finest_m: 6.,
        shape_corridor: true,
        assembly: travertine_asm,
    };
    let mods = corridor_locus_modulations(&spec);
    let surface = shape_modulated_corridor(
        &k,
        &course,
        &|_, _| 36.,
        &mods,
        &Edge::still(77, "travertine surface", 6.),
    )
    .unwrap()
    .unwrap();
    let realized = realize_corridor_locus(&k, &spec, Some(&surface)).unwrap();
    assert!(
        matches!(realized.crest_geometry, Geometry::MultiLineString { .. }),
        "SteppedTiers planform must realize multiple transverse tier crests"
    );
    assert!(
        realized.recession_gorge_axis.is_none(),
        "SteppedBenches travertine deformation must not emit a deep monolithic recession gorge"
    );
    assert!(
        realized.earthworks.iter().any(|e| e.displacement_m > 0.)
            && realized.earthworks.iter().any(|e| e.displacement_m < 0.),
        "Ponded rimstone sill + dammed lower pool must combine positive sill rims and depressed pool basins"
    );

    // 2. `decompose_course_stretch` locks onto real physical shelves at x = 360 and x = 580 rather
    //    than uniform 1/N division (which would put 2 steps at 375 and 625, or 3 at 333, 500, 667).
    let steps = decompose_course_stretch(
        &StretchDecomposeSpec {
            seed: 77,
            whole_id: Id::from_name("stepped-stretch"),
            course: &course,
            course_len_m: 1_000.,
            start_frac: 0.25,
            end_frac: 0.75,
            total_drop_m: 24.,
            finest_m: 8.,
        },
        &|pt, _| {
            let s1 = if pt[0] < 352. {
                0.
            } else if pt[0] > 368. {
                -14.
            } else {
                -14. * ((pt[0] - 352.) / 16.)
            };
            let s2 = if pt[0] < 572. {
                0.
            } else if pt[0] > 588. {
                -10.
            } else {
                -10. * ((pt[0] - 572.) / 16.)
            };
            Ok(CourseStationSample {
                value: 150. - 0.005 * pt[0] + s1 + s2,
                modifier: if pt[0] < 365. { 0.85 } else { 0.55 },
                width_m: 32.,
            })
        },
    )
    .unwrap();
    assert!(steps.len() >= 2);
    assert!(
        steps.iter().any(|s| (s.point[0] - 360.).abs() <= 14.)
            && steps.iter().any(|s| (s.point[0] - 580.).abs() <= 14.),
        "profile-driven stretch decomposition must lock onto physical shelves near x=360 and x=580, got {steps:?}"
    );
}
