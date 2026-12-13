use super::*;
use crate::{chance::Chance, forming::Edge, spatial::Point};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{
    regions::rectangle,
    spatial::{Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};

#[test]
fn independent_six_dimension_resolution_authority_and_named_roles_project_to_gis() {
    let river = Id::from_name("great-trunk");
    // Rare World Major Falls: Existence & River relationship are Determined, Location is an
    // approximate river interval, Extent/Structure/Composition remain Open, and Existence is
    // Required while Structure stays free for generation!
    let world_falls = Established::generated(
        Id::from_name("niagara-falls"),
        CourseInterval::new(river, 10_000., 14_000., 80_000.),
    )
    .with_resolution(ResolutionState::coarse_landmark(
        DimensionResolution::Open,
        DimensionResolution::Determined,
    ))
    .with_authority(
        FeatureAuthority::generated()
            .with_dimension(ResolutionDimension::Existence, AuthoringLevel::Required),
    );

    let profile = world_falls.profile();
    assert_eq!(profile.commitment, Commitment::Established);
    assert_eq!(profile.resolution.existence, DimensionResolution::Determined);
    assert_eq!(profile.resolution.location, DimensionResolution::Approximate);
    assert_eq!(profile.resolution.structure, DimensionResolution::Open);
    assert!(profile.authority.is_locked(ResolutionDimension::Existence));
    assert!(!profile.authority.is_locked(ResolutionDimension::Structure));

    // One subject exposes multiple named GIS roles simultaneously (locus + course interval + mist).
    let meta = SubjectMeta::default()
        .with_subject_id(world_falls.id)
        .with_profile(profile)
        .with_role(Locus::within([12_000., 0.], 2_000.).to_named_role("approximate-drop"))
        .with_role(world_falls.subject.to_named_role(
            "reach-interval",
            Geometry::LineString {
                coordinates: vec![Position::xy(10_000., 0.), Position::xy(14_000., 0.)],
            },
        ))
        .with_role(
            Influence::new(
                world_falls.id,
                Geometry::Point {
                    coordinates: Position::xy(12_000., 0.),
                },
                3_000.,
                0.85,
            )
            .to_named_role("mist"),
        );
    assert_eq!(meta.roles.len(), 3);
    assert_eq!(meta.roles[0].name, "approximate-drop");
    assert_eq!(meta.roles[1].name, "reach-interval");
    assert_eq!(meta.roles[2].name, "mist");
}

#[test]
fn radius_test_separates_locus_influence_and_spacing() {
    let k = NativeGeos::new(0.01).unwrap();
    let center = [1000., 2000.];
    let locus = Locus::within(center, 500.);
    assert_eq!(locus.capture_bounds(), Bounds(500., 1500., 1500., 2500.));
    assert!(locus.accepts([1300., 2000.], 10.));
    assert!(!locus.accepts([1600., 2000.], 10.));

    let cause = Id::from_name("off-map-volcano");
    let origin = Geometry::Point {
        coordinates: Position::XY([0., 0.]),
    };
    let inf = Influence::new(cause, origin, 50_000., 1.0);
    let cb = inf.capture_bounds(&k).unwrap();
    assert_eq!(cb, Bounds(-50_000., -50_000., 50_000., 50_000.));
    assert!(inf.distance_within(&k, [30_000., 0.]).unwrap().is_some());
    assert!(inf.distance_within(&k, [60_000., 0.]).unwrap().is_none());

    let regular = Spacing::new(1000., 0.0);
    let clustered = Spacing::new(1000., 0.7);
    assert!(
        clustered.min_separation(200., 200.) < regular.min_separation(200., 200.),
        "higher clustering must permit tighter groupings"
    );
}

#[test]
fn world_defers_steep_river_swath_promotes_rare_giant_and_region_generatively_realizes_peers() {
    let river = Id::from_name("escarpment-trunk");
    // 50 km river descending a smooth coarse World ramp (no vertical cliff in the 10 km World DEM!).
    let world_pts: Vec<Point> = (0..=5).map(|i| [i as f64 * 10_000., 0.]).collect();
    let world_profile = CourseProfile::from_points(river, world_pts).unwrap();
    // Elevation descends 600 m across 50 km smoothly (1.2% coarse escarpment slope).
    let world_elev = |p: Point| Ok((800. - 0.012 * p[0]).max(100.));

    // 1. At World scale (10 km spacing), ordinary waterfalls remain an unresolved WholePopulation
    //    CourseSwath (existence = Open, location = Approximate, relationships = Determined).
    let world_swaths = probe_course_swaths(
        &world_profile,
        &world_elev,
        CourseSwathProbeSpec {
            sample_step_m: 2_500.,
            window_m: 10_000.,
            ambient_window_m: 30_000.,
            min_grade: 0.008,
            min_total_drop_m: 100.,
            merge_gap_m: 5_000.,
        },
    )
    .unwrap();
    assert_eq!(world_swaths.len(), 1, "World records one steep escarpment swath");
    assert_eq!(
        world_swaths[0].accounting,
        PopulationAccounting::WholePopulation
    );
    assert_eq!(
        world_swaths[0].profile().resolution.existence,
        DimensionResolution::Open
    );

    // 2. World promotes ONLY rare iconic extreme-tail giant (Niagara-class at 12 km), discounting it.
    let promoted = promote_rare_course_landmarks(
        "major-waterfall",
        vec![
            RareCourseCandidate {
                course: river,
                interval: CourseInterval::new(river, 11_000., 13_000., 50_000.),
                prominence: 9.5, // Iconic giant
                subject: "Niagara".to_string(),
            },
            RareCourseCandidate {
                course: river,
                interval: CourseInterval::new(river, 30_000., 31_000., 50_000.),
                prominence: 2.0, // Ordinary steep reach -> stays deferred!
                subject: "Ordinary".to_string(),
            },
        ],
        RarePromotionSpec {
            min_prominence: 7.0,
            min_separation_m: 15_000.,
            accounting_weight: 0.95,
            accounted_half_span_m: 2_000.,
            accounted_margin_m: 1_500.,
        },
    );
    assert_eq!(promoted.landmarks.len(), 1);
    assert_eq!(promoted.landmarks[0].subject, "Niagara");
    assert_eq!(promoted.accounted.len(), 1);
    // Inside Niagara's stretch, WholePopulation swath residual is heavily discounted.
    let res_at_giant = world_swaths[0].residual_at(12_000., &promoted.accounted);
    let res_downstream = world_swaths[0].residual_at(32_000., &promoted.accounted);
    assert!(res_at_giant < res_downstream * 0.1);

    // 3. Regional map (250 m spacing, RealizePeers) refines the river with fine geometry and
    //    generatively resolves the remaining swath into MULTIPLE competing outcomes:
    //    - Hard caprock over soft rock (around 24 km and 38 km) -> SingleDrop / Cataract + StepDrop shaping!
    //    - Uniform softer steep rock (around 31 km) -> Rapids!
    let fine_pts: Vec<Point> = (0..=100).map(|i| [i as f64 * 500., 0.]).collect();
    let child_profile = CourseProfile::from_points(river, fine_pts).unwrap();
    let child_swaths: Vec<_> = world_swaths
        .iter()
        .filter_map(|sw| sw.remap(&world_profile, &child_profile, 200.))
        .collect();
    assert_eq!(child_swaths.len(), 1);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum RegionalWaterForm {
        SingleWaterfall,
        Rapids,
    }

    // Local rock hardness contrast: caprock ledges near 24 km and 38 km, uniform steep rock at 31 km.
    let probe_rock_contrast = |p: Point, _station: f64| -> Result<(f64, f64), String> {
        let caprock_jump = if (p[0] - 24_000.).abs() < 800. || (p[0] - 38_000.).abs() < 800. {
            0.75
        } else {
            0.05
        };
        let local_grade = 0.015 + 0.04 * caprock_jump;
        Ok((local_grade, caprock_jump))
    };

    let course_rule = CourseRule {
        probe: &probe_rock_contrast,
        decide: &|opp, _chance| {
            let (grade, caprock_jump) = *opp.local_evidence;
            if caprock_jump > 0.4 {
                Some(CourseOutcome {
                    outcome: RegionalWaterForm::SingleWaterfall,
                    half_span_m: 350.,
                    priority: opp.residual_intensity * (1. + caprock_jump * 3.),
                    accounting_weight: 0.85,
                    accounting_margin_m: 600.,
                    shaping: vec![GroundShaping::StepDrop {
                        crest: opp.position,
                        tangent: opp.tangent,
                        drop_m: 18.,
                        width_m: 45.,
                        pool_depth_m: 6.,
                        pool_length_m: 90.,
                    }],
                })
            } else if grade >= 0.012 && (opp.station_m - 31_000.).abs() < 1_500. {
                Some(CourseOutcome {
                    outcome: RegionalWaterForm::Rapids,
                    half_span_m: 1_200.,
                    priority: opp.residual_intensity,
                    accounting_weight: 0.6,
                    accounting_margin_m: 400.,
                    shaping: vec![],
                })
            } else {
                None
            }
        },
    };
    let realization = realize_along_course(
        &child_profile,
        &child_swaths,
        &promoted.accounted,
        &course_rule,
        CourseRealizeSpec {
            sample_step_m: 500.,
            spacing: Spacing::new(4_000., 0.3),
            min_residual_intensity: 0.5,
            carry_remainder_share: 0.6,
        },
        Chance::for_seed(77, "regional river falls"),
    )
    .unwrap();

    // Must realize MULTIPLE features along ONE river (no 1-per-river cap!) and NONE inside
    // Niagara's accounted stretch around 12 km.
    let falls: Vec<_> = realization
        .realized
        .iter()
        .filter(|r| r.outcome == RegionalWaterForm::SingleWaterfall)
        .collect();
    let rapids: Vec<_> = realization
        .realized
        .iter()
        .filter(|r| r.outcome == RegionalWaterForm::Rapids)
        .collect();
    assert_eq!(
        falls.len(),
        2,
        "must realize two independent waterfalls along the same river: {falls:?}"
    );
    assert_eq!(rapids.len(), 1, "uniform steep stretch resolves into rapids");
    assert!(
        realization
            .realized
            .iter()
            .all(|r| (r.peak_station_m - 12_000.).abs() > 3_000.),
        "must not double-count inside Niagara's accounted stretch"
    );
    assert!(
        falls
            .iter()
            .all(|f| matches!(f.shaping.as_slice(), [GroundShaping::StepDrop { .. }])),
        "realized waterfalls must carry StepDrop bed shaping"
    );
    assert!(
        !realization.remainder.is_empty()
            && realization
                .remainder
                .iter()
                .all(|sw| sw.accounting == PopulationAccounting::UnresolvedRemainder),
        "must emit UnresolvedRemainder swath for finer City/Ground scales"
    );
}

#[test]
fn course_interval_remaps_cleanly_across_clipping_and_meandering() {
    let river = Id::from_name("great-river");
    let parent_pts: Vec<Point> = (0..=10).map(|i| [i as f64 * 1000., 0.]).collect();
    let parent = CourseProfile::from_points(river, parent_pts).unwrap();
    let parent_fall = CourseInterval::new(river, 3800., 4400., parent.total_m());

    // Child map clips to x in [2500, 7500] and adds a subtle 40 m meander.
    let child_pts: Vec<Point> = (0..=50)
        .map(|i| {
            let x = 2500. + i as f64 * 100.;
            let y = ((x - 2500.) / 500.).sin() * 40.;
            [x, y]
        })
        .collect();
    let child = CourseProfile::from_points(river, child_pts).unwrap();

    let remapped = child
        .remap_interval(&parent, parent_fall, 120.)
        .expect("fall lies inside clipped child reach");
    let (mid_pt, _) = child.sample_at(remapped.midpoint_m());
    assert!(
        (mid_pt[0] - 4100.).abs() < 120.,
        "remapped midpoint should stay near x=4100, got {:?}",
        mid_pt
    );

    let off_map = CourseInterval::new(river, 500., 900., parent.total_m());
    assert!(
        child.remap_interval(&parent, off_map, 120.).is_none(),
        "upstream fall outside child clip must not remap onto child reach"
    );
}

#[test]
fn refine_course_commitments_preserves_parent_identity_retains_unmatched_and_discovers_peers() {
    let river = Id::from_name("paired-drop-river");
    let pts: Vec<Point> = (0..=100).map(|i| [i as f64 * 100., 0.]).collect();
    let profile = CourseProfile::from_points(river, pts).unwrap();

    // Parent has TWO established falls:
    // - Drop A at 2.5 km (matched at child scale)
    // - Iconic World Falls at 5.0 km (temporarily smooth in child DEM -> MUST be RetainedParent!)
    let drop_a_id = Id::from_name("parent-drop-a");
    let iconic_id = Id::from_name("iconic-world-falls");
    let established = vec![
        Established::generated(drop_a_id, CourseInterval::new(river, 2300., 2700., 10_000.)),
        Established::required(iconic_id, CourseInterval::new(river, 4800., 5200., 10_000.)),
    ];

    // Child terrain reveals Drop A (25 m) AND a sharper Drop B (50 m) at 7.5 km!
    let fine_elev = |p: Point| {
        let x = p[0];
        let base = 400. - 0.002 * x;
        let drop_a = 25. / (1. + ((x - 2500.) / 55.).exp());
        let drop_b = 50. / (1. + ((x - 7500.) / 45.).exp());
        Ok(base + drop_a + drop_b)
    };
    let fine_spec = CourseProfileSpec {
        sample_step_m: 25.,
        windows_m: vec![100., 250.],
        background_window_m: 1500.,
        min_drop_m: 10.,
        min_grade: 0.05,
        drop_contrast_ratio: 2.0,
        merge_gap_m: 300.,
    };
    let probed = probe_course_profile(&profile, &fine_elev, &fine_spec).unwrap();
    assert_eq!(probed.len(), 2);

    let refined = refine_course_commitments(
        river,
        "waterfall",
        &established,
        &probed,
        |iv| *iv,
        |b| b.interval,
        400.,
        200.,
        |_, b| b.interval,
        |p| Some(p.subject),
        |_, b| b.interval,
    );
    assert_eq!(refined.len(), 3);

    // 1. Parent Drop A keeps its ID at 2.5 km and does NOT teleport to sharper Drop B at 7.5 km!
    let a = refined.iter().find(|r| r.established.id == drop_a_id).unwrap();
    assert_eq!(a.origin, RefinementOrigin::MatchedParent);
    assert!((a.established.subject.midpoint_m() - 2500.).abs() < 200.);

    // 2. Iconic World Falls at 5.0 km is retained cleanly rather than silently dropped!
    let iconic = refined.iter().find(|r| r.established.id == iconic_id).unwrap();
    assert_eq!(iconic.origin, RefinementOrigin::RetainedParent);
    assert!(iconic
        .established
        .authority
        .is_locked(ResolutionDimension::Existence));

    // 3. Drop B at 7.5 km gets a fresh deterministic ID distinct from both parents!
    let b = refined
        .iter()
        .find(|r| r.origin == RefinementOrigin::Discovered)
        .unwrap();
    assert_ne!(b.established.id, drop_a_id);
    assert_ne!(b.established.id, iconic_id);
    assert!((b.established.subject.midpoint_m() - 7500.).abs() < 200.);

    // Uniform steep reach probes as Rapids (not a chain of waterfalls).
    let uniform_steep = |p: Point| Ok(1000. - 0.08 * p[0]);
    let rapids = probe_course_profile(&profile, &uniform_steep, &fine_spec).unwrap();
    assert_eq!(rapids.len(), 1);
    assert_eq!(rapids[0].morphology, BreakMorphology::Rapids);
}

#[test]
fn network_realization_discounts_established_giants_and_favors_fault_junctions() {
    let faults = vec![
        vec![[0., 5000.], [10_000., 5000.]],
        vec![[5000., 0.], [5000., 10_000.]],
        vec![[8500., 0.], [8500., 10_000.]],
    ];
    // Established giant volcano ALREADY occupies the junction at (5000, 5000).
    let giant = AccountedFootprint::new([5000., 5000.], 1500., 0.98);
    let swath = NetworkSwath::whole(|_: Point| Ok(0.55), "volcanic-arc");

    let net_rule = NetworkRule {
        probe: &|_, at_junc| Ok(at_junc),
        decide: &|opp, _| {
            Some(SiteOutcome {
                outcome: if *opp.local_evidence {
                    "junction-vent"
                } else {
                    "fissure-cone"
                },
                characteristic_size_m: 800.,
                priority: opp.residual_intensity,
                accounting_weight: 0.7,
                shaping: vec![GroundShaping::BuildEdifice {
                    center: opp.position,
                    radius_m: 400.,
                    height_m: 180.,
                    crater_depth_m: 25.,
                }],
            })
        },
    };
    let realized = realize_along_network(
        &faults,
        &swath,
        &[giant],
        &net_rule,
        NetworkRealizeSpec {
            step_m: 400.,
            spacing: Spacing::new(2200., 0.3),
            junction_radius_m: 350.,
            junction_boost: 2.4,
            min_residual_intensity: 0.75,
        },
        Chance::for_seed(19, "fault vents"),
    )
    .unwrap();

    // The un-accounted junction at (8500, 5000) spawns a vent, while the giant at (5000, 5000)
    // is discounted and does NOT get double-counted!
    assert!(!realized.is_empty());
    assert!(
        realized
            .iter()
            .any(|v| v.at_junction && (v.position[0] - 8500.).abs() < 450.),
        "expected vent at un-accounted fault junction (8500, 5000): {realized:?}"
    );
    assert!(
        realized
            .iter()
            .all(|v| (v.position[0] - 5000.).hypot(v.position[1] - 5000.) > 1800.),
        "must discount established giant at (5000, 5000) instead of double-counting: {realized:?}"
    );
    assert!(matches!(
        realized[0].shaping.as_slice(),
        [GroundShaping::BuildEdifice { .. }]
    ));
}

#[test]
fn potential_in_region_realizes_competing_formations_and_respects_empty_crops() {
    let k = NativeGeos::new(0.01).unwrap();
    let plateau_rim = rectangle(Bounds(0., 0., 10_000., 10_000.));

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum RimFormation {
        SlotCanyon,
        SpireCluster,
    }

    // West half has high drainage (favors SlotCanyon + CarveCorridor); east half is dry brittle
    // sandstone (favors SpireCluster + BuildEdifice).
    let potential = Potential::new(|p: Point| {
        let rim = (-((p[1] - 5000.) / 1500.).powi(2)).exp();
        Ok(rim)
    });
    let rim_rule = RegionRule {
        probe: &|p: Point| Ok(p[0] < 5000.),
        decide: &|opp, _| {
            if *opp.local_evidence {
                Some(SiteOutcome {
                    outcome: RimFormation::SlotCanyon,
                    characteristic_size_m: 1200.,
                    priority: opp.residual_intensity,
                    accounting_weight: 0.75,
                    shaping: vec![GroundShaping::CarveCorridor {
                        axis: vec![opp.position, [opp.position[0], opp.position[1] + 600.]],
                        width_m: 120.,
                        depth_m: 65.,
                        wall_steepness: 0.9,
                    }],
                })
            } else {
                Some(SiteOutcome {
                    outcome: RimFormation::SpireCluster,
                    characteristic_size_m: 900.,
                    priority: opp.residual_intensity,
                    accounting_weight: 0.65,
                    shaping: vec![GroundShaping::BuildEdifice {
                        center: opp.position,
                        radius_m: 220.,
                        height_m: 90.,
                        crater_depth_m: 0.,
                    }],
                })
            }
        },
    };
    let realized = realize_potential_in_region(
        RegionGround {
            kernel: &k,
            area: &plateau_rim,
        },
        &potential,
        &[],
        &rim_rule,
        RegionRealizeSpec {
            sample_count: 160,
            spacing: Spacing::new(2500., 0.3),
            min_residual_intensity: 0.6,
        },
        Chance::for_seed(55, "plateau rim"),
    )
    .unwrap();

    assert!(realized
        .iter()
        .any(|r| r.outcome == RimFormation::SlotCanyon));
    assert!(realized
        .iter()
        .any(|r| r.outcome == RimFormation::SpireCluster));

    // A small crop far from the rim (low potential) legitimately resolves empty (0 occurrences).
    let flat_crop = rectangle(Bounds(0., 0., 1500., 1500.));
    let empty_rule = RegionRule {
        probe: &|_| Ok(true),
        decide: &|opp, _| {
            Some(SiteOutcome {
                outcome: RimFormation::SlotCanyon,
                characteristic_size_m: 800.,
                priority: opp.residual_intensity,
                accounting_weight: 0.7,
                shaping: vec![],
            })
        },
    };
    let empty = realize_potential_in_region(
        RegionGround {
            kernel: &k,
            area: &flat_crop,
        },
        &potential,
        &[],
        &empty_rule,
        RegionRealizeSpec {
            sample_count: 80,
            spacing: Spacing::new(1500., 0.2),
            min_residual_intensity: 0.6,
        },
        Chance::for_seed(55, "flat crop"),
    )
    .unwrap();
    assert!(empty.is_empty(), "low-potential crop must legitimately resolve empty");
}

#[test]
fn crest_articulation_splits_into_multiple_arms_around_channel_island() {
    let k = NativeGeos::new(0.01).unwrap();
    let river = Id::from_name("wide-cataract");
    let profile = CourseProfile::from_points(river, vec![[0., 0.], [1000., 0.]]).unwrap();

    let outer = vec![
        Position::xy(0., -100.),
        Position::xy(1000., -100.),
        Position::xy(1000., 100.),
        Position::xy(0., 100.),
        Position::xy(0., -100.),
    ];
    let island = vec![
        Position::xy(460., -25.),
        Position::xy(540., -25.),
        Position::xy(540., 25.),
        Position::xy(460., 25.),
        Position::xy(460., -25.),
    ];
    let channel = Geometry::Polygon {
        coordinates: vec![outer, island],
    };

    let arms = articulate_course_crest(&k, &channel, &profile, 500., 150.).unwrap();
    assert_eq!(
        arms.len(),
        2,
        "island inside channel must divide waterfall crest into two arms: {arms:?}"
    );
}

#[test]
fn delineate_potential_with_hysteresis_rejects_specks_and_preserves_dry_island() {
    let k = NativeGeos::new(0.01).unwrap();
    let area = rectangle(Bounds(0., 0., 10_000., 10_000.));
    let marsh_potential = Potential::new(|p: Point| -> Result<f64, String> {
        let d_marsh = (p[0] - 5000.).hypot(p[1] - 5000.);
        let d_puddle = (p[0] - 1200.).hypot(p[1] - 1200.);
        let main: f64 = if d_marsh < 800. {
            0.15
        } else if d_marsh < 2400. {
            0.85
        } else if d_marsh < 3000. {
            0.48
        } else {
            0.05
        };
        let puddle: f64 = if d_puddle < 700. { 0.50 } else { 0.0 };
        Ok(main.max(puddle))
    });

    let edge = Edge::still(11, "wetland-test", 250.);
    let regions = delineate_potential(
        &k,
        &area,
        &marsh_potential,
        DelineationSpec {
            threshold: 0.70,
            hysteresis_low: Some(0.40),
            min_area_km2: 0.2,
            mesh_m: 250.,
        },
        &edge,
    )
    .unwrap();

    assert_eq!(
        regions.len(),
        1,
        "sub-threshold puddle must be excluded while main marsh survives"
    );
    let center = Geometry::Point {
        coordinates: Position::XY([5000., 5000.]),
    };
    let ring = Geometry::Point {
        coordinates: Position::XY([5000., 6600.]),
    };
    assert!(
        k.relation(&regions[0].geometry, &ring, Predicate::Covers)
            .unwrap(),
        "marsh ring should be covered"
    );
    assert!(
        !k.relation(&regions[0].geometry, &center, Predicate::Covers)
            .unwrap(),
        "dry interior island must remain uncovered inside marsh polygon"
    );
}

#[test]
fn decompose_complex_preserves_part_of_across_partial_frame_crop() {
    let complex_id = Id::from_name("great-cataract-complex");
    let drops = vec![
        ("upper-step", [1000., 1000.]),
        ("lower-step", [4500., 1000.]),
    ];
    let child_frame = Bounds(3000., 0., 6000., 2000.);
    let members = decompose_complex(complex_id, child_frame, drops, |d| d.1, 200.);
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].data.0, "lower-step");
    assert_eq!(members[0].whole_id, complex_id);
    assert_eq!(members[0].relation, Relation::PartOf { whole: complex_id });
}

#[test]
fn manifest_from_links_off_map_influence_with_explicit_manifestation_of() {
    let k = NativeGeos::new(0.01).unwrap();
    let volcano_id = Id::from_name("off-map-caldera");
    let off_map_origin = Geometry::Point {
        coordinates: Position::XY([-2000., 5000.]),
    };
    let heat = Influence::new(volcano_id, off_map_origin, 6000., 0.9);
    let child_frame = Bounds(0., 0., 10_000., 10_000.);
    let cb = heat.capture_bounds(&k).unwrap();
    assert!(
        cb.2 >= child_frame.0,
        "padded influence bounds must intersect child frame"
    );

    let near_site = Id::from_name("valley-spring-near");
    let far_site = Id::from_name("valley-spring-far");
    let outcomes = manifest_from(
        &k,
        &[heat],
        &[(near_site, [1500., 5000.]), (far_site, [9000., 5000.])],
        |_, _, active| {
            let (inf, dist) = active[0];
            Ok(Some((
                format!("thermal-spring:{dist:.0}m"),
                format!("heated by off-map source (strength {:.1})", inf.strength),
            )))
        },
    )
    .unwrap();

    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].causes, vec![volcano_id]);
    let map_rels = outcomes[0]
        .relation
        .to_map_relations(&|_| "Mount Caldera".into());
    assert_eq!(map_rels.len(), 1);
    assert_eq!(map_rels[0].kind, "manifestationOf");
    assert_eq!(map_rels[0].target_id, volcano_id);
}

#[test]
fn articulate_body_and_generalize_produce_asymmetric_extent_and_summary() {
    let k = NativeGeos::new(0.01).unwrap();
    let area = rectangle(Bounds(0., 0., 10_000., 10_000.));
    let locus = Locus::within([5000., 5000.], 600.);
    let ridge_elev = |p: Point| {
        let dy = (p[1] - 5000.).abs();
        let dx = (p[0] - 5000.).abs();
        Ok(1000. - 0.05 * dx - 0.35 * dy)
    };
    let body = articulate_body_contour(
        &k,
        &area,
        locus,
        &ridge_elev,
        BodyArticulationSpec {
            characteristic_m: 1200.,
            relief_scale_m: 150.,
            mesh_m: 200.,
            seed: 42,
            purpose: "test-edifice",
        },
    )
    .unwrap()
    .expect("should produce a body polygon");

    let b = body.capture_bounds(&k).unwrap();
    let width = b.2 - b.0;
    let height = b.3 - b.1;
    assert!(
        width > height * 1.15,
        "terrain-guided articulation should elongate along the ridge rather than draw a circle (w={width:.0}, h={height:.0})"
    );

    let env = generalize_envelope(&k, &[body]).unwrap().unwrap();
    assert!(k.area(&env.geometry).unwrap() > 0.);
    let gl = generalize_locus(&[([1000., 0.], 1.), ([3000., 0.], 1.)]).unwrap();
    assert!((gl.position[0] - 2000.).abs() < 1e-6);
    assert!((gl.uncertainty_m.unwrap() - 1000.).abs() < 1e-6);
}
