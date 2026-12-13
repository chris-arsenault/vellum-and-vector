use super::*;
use crate::{chance::Chance, forming::Edge, spatial::Point};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{
    regions::rectangle,
    spatial::{Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use atlas_publication::identity::Lineage;

fn poly_rect(w: f64, s: f64, e: f64, n: f64) -> Geometry {
    rectangle(Bounds(w, s, e, n))
}

fn line(pts: &[Point]) -> Geometry {
    Geometry::LineString {
        coordinates: pts.iter().copied().map(Position::XY).collect(),
    }
}

fn diamond_body(center: Point, half_x: f64, half_y: f64) -> Body {
    let geom = Geometry::Polygon {
        coordinates: vec![vec![
            Position::xy(center[0], center[1] - half_y),
            Position::xy(center[0] + half_x, center[1]),
            Position::xy(center[0], center[1] + half_y),
            Position::xy(center[0] - half_x, center[1]),
            Position::xy(center[0], center[1] - half_y),
        ]],
    };
    Body::new(geom, (2. * half_x * half_y).sqrt())
}

#[test]
fn independent_six_dimension_resolution_authority_and_named_roles_project_to_gis() {
    let river = Id::from_name("great-trunk");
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
    assert_eq!(
        profile.resolution.existence,
        DimensionResolution::Determined
    );
    assert_eq!(
        profile.resolution.location,
        DimensionResolution::Approximate
    );
    assert_eq!(profile.resolution.structure, DimensionResolution::Open);
    assert!(profile.authority.is_locked(ResolutionDimension::Existence));
    assert!(!profile.authority.is_locked(ResolutionDimension::Structure));

    let meta = SubjectMeta::default()
        .with_place_id(world_falls.id)
        .with_profile(profile)
        .with_role(Locus::within([12_000., 0.], 2_000.).to_named_role("approximate-drop"))
        .with_role(
            world_falls
                .subject
                .to_named_role("reach-interval", line(&[[10_000., 0.], [14_000., 0.]])),
        )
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
    assert_eq!(meta.place_id, Some(world_falls.id));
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
    assert!(locus.accepts(&k, [1300., 2000.], 10.).unwrap());
    assert!(!locus.accepts(&k, [1600., 2000.], 10.).unwrap());

    let cause = Id::from_name("off-map-volcano");
    let origin = Geometry::Point {
        coordinates: Position::XY([0., 0.]),
    };
    let inf = Influence::new(cause, origin, 50_000., 1.0);
    assert_eq!(
        inf.capture_bounds(&k).unwrap(),
        Bounds(-50_000., -50_000., 50_000., 50_000.)
    );
    assert!(inf.distance_within(&k, [30_000., 0.]).unwrap().is_some());
    assert!(inf.distance_within(&k, [60_000., 0.]).unwrap().is_none());

    let regular = Spacing::new(1000., 0.0);
    let clustered = Spacing::new(1000., 0.7);
    assert!(clustered.min_separation(200., 200.) < regular.min_separation(200., 200.));
}

#[test]
fn keeping_parent_beats_moving_its_name_on_courses_and_2d_loci() {
    let k = NativeGeos::new(0.01).unwrap();
    let lineage = Lineage::of_world(101).refined(b"province-a");

    // --- 1. Course reconciliation: parent waterfall's own peak disappears ---
    let river = Id::from_name("rim-test-river");
    let parent_fall_id = Id::from_name("old-falls");
    let established_course = vec![Established::generated(
        parent_fall_id,
        CourseInterval::new(river, 1_000., 4_000., 20_000.),
    )];
    // Two neighbors remain: one on the far outer rim of the old stretch [3_600, 4_000], and one
    // across a gap [4_300, 4_700]. Neither may steal `old-falls`'s name!
    let course_cands = vec![
        CourseInterval::new(river, 3_600., 4_000., 20_000.),
        CourseInterval::new(river, 4_300., 4_700., 20_000.),
    ];
    let course_cb = CourseRefineCallbacks {
        parent_interval: &|iv: &CourseInterval| *iv,
        cand_interval: &|iv: &CourseInterval| *iv,
        on_match: &|_, c| RefinedSubject::new(*c, ResolutionState::determined()),
        on_retain: &|p| Some(RefinedSubject::new(p.subject, p.resolution)),
        on_discover: &|_, c| {
            RefinedSubject::new(
                *c,
                ResolutionState::coarse_landmark(
                    DimensionResolution::Open,
                    DimensionResolution::Determined,
                ),
            )
        },
    };
    let course_out = refine_course_commitments(
        RefineScope {
            lineage,
            scope_id: river,
            tag: "waterfall",
        },
        &established_course,
        &course_cands,
        &course_cb,
    );
    let retained_fall = course_out
        .iter()
        .find(|r| r.established.id == parent_fall_id)
        .expect("parent waterfall must be retained in place");
    assert_eq!(retained_fall.origin, RefinementOrigin::RetainedParent);
    assert_eq!(retained_fall.established.subject.start_m, 1_000.);
    assert_eq!(retained_fall.established.subject.end_m, 4_000.);
    let discovered_falls: Vec<_> = course_out
        .iter()
        .filter(|r| r.origin == RefinementOrigin::Discovered)
        .collect();
    assert_eq!(
        discovered_falls.len(),
        2,
        "both rim and gap neighbors must become fresh discoveries, never stealing parent ID"
    );

    // --- 2. 2D Locus reconciliation (volcano, tear, ward, settlement): ---
    let scope_id = Id::from_name("volcanic-province");
    let approx_volcano_id = Id::from_name("mount-cinder");
    let pinned_ward_id = Id::from_name("sanctuary-ward");
    let established_sites = vec![
        // Approximate parent volcano at (5000, 5000) ± 1000 m; its own peak is gone and a neighbor
        // sits on the outer rim at (5700, 5000) (70% toward the edge).
        Established::generated(approx_volcano_id, Locus::within([5_000., 5_000.], 1_000.)),
        // Determined/pinned parent ward at (9000, 5000); a neighbor sits 100 m away inside
        // snap_tolerance_m = 200 m (50% of snap tolerance -> score 0.50 < retain 0.70!).
        Established::pinned(pinned_ward_id, Locus::exact([9_000., 5_000.])),
    ];
    let site_cands = vec![[5_700., 5_000.], [9_100., 5_000.]];
    let locus_cb = LocusRefineCallbacks {
        parent_locus: &|l: &Locus| *l,
        cand_point: &|p: &Point| *p,
        on_match: &|_, &pt| RefinedSubject::new(Locus::exact(pt), ResolutionState::determined()),
        on_retain: &|p| Some(RefinedSubject::new(p.subject, p.resolution)),
        on_discover: &|_, &pt| {
            RefinedSubject::new(
                Locus::exact(pt),
                ResolutionState::coarse_landmark(
                    DimensionResolution::Approximate,
                    DimensionResolution::Open,
                ),
            )
        },
    };
    let site_out = refine_locus_commitments(
        &k,
        RefineScope {
            lineage,
            scope_id,
            tag: "site",
        },
        &established_sites,
        &site_cands,
        200.,
        &locus_cb,
    )
    .unwrap();
    for parent_id in [approx_volcano_id, pinned_ward_id] {
        let entry = site_out
            .iter()
            .find(|r| r.established.id == parent_id)
            .expect("parent must be retained rather than moved to neighbor");
        assert_eq!(entry.origin, RefinementOrigin::RetainedParent);
    }
    assert_eq!(
        site_out
            .iter()
            .filter(|r| r.origin == RefinementOrigin::Discovered)
            .count(),
        2,
        "both outer-rim and off-site 2D neighbors must become fresh discoveries"
    );

    // Conversely, a genuine refinement right near the parent's center DOES match cleanly!
    let true_cands = vec![[5_200., 5_000.], [9_030., 5_000.]];
    let matched_out = refine_locus_commitments(
        &k,
        RefineScope {
            lineage,
            scope_id,
            tag: "site",
        },
        &established_sites,
        &true_cands,
        200.,
        &locus_cb,
    )
    .unwrap();
    assert_eq!(matched_out.len(), 2);
    assert!(matched_out
        .iter()
        .all(|r| r.origin == RefinementOrigin::MatchedParent));
}

#[test]
fn refine_advances_matched_resolution_monotonically_and_keeps_discoveries_truthful() {
    let k = NativeGeos::new(0.01).unwrap();
    let lineage = Lineage::of_world(202).refined(b"province-b");
    let river = Id::from_name("advancing-river");
    let parent_id = Id::from_name("coarse-cataract");

    // Coarse parent: Existence=Determined, Location=Approximate, Extent=Open, Structure=Open.
    let parent_state = ResolutionState::coarse_landmark(
        DimensionResolution::Open,
        DimensionResolution::Determined,
    );
    let established = vec![Established::generated(
        parent_id,
        CourseInterval::new(river, 2_000., 3_000., 10_000.),
    )
    .with_resolution(parent_state)];

    // Child refines the parent's location to Determined and extent to Approximate, while leaving
    // internal Structure and Composition still Open. It also discovers a peer waterfall whose
    // internal structure is still Open.
    let child_refined_state = ResolutionState {
        existence: DimensionResolution::Determined,
        location: DimensionResolution::Determined,
        extent: DimensionResolution::Approximate,
        structure: DimensionResolution::Open,
        composition: DimensionResolution::Open,
        relationships: DimensionResolution::Determined,
    };
    let candidates = vec![
        CourseInterval::new(river, 2_350., 2_650., 10_000.),
        CourseInterval::new(river, 7_200., 7_500., 10_000.),
    ];
    let cb = CourseRefineCallbacks {
        parent_interval: &|iv: &CourseInterval| *iv,
        cand_interval: &|iv: &CourseInterval| *iv,
        on_match: &|_, c| RefinedSubject::new(*c, child_refined_state),
        on_retain: &|p| Some(RefinedSubject::new(p.subject, p.resolution)),
        on_discover: &|_, c| RefinedSubject::new(*c, child_refined_state),
    };
    let out = refine_course_commitments(
        RefineScope {
            lineage,
            scope_id: river,
            tag: "falls",
        },
        &established,
        &candidates,
        &cb,
    );
    let matched = out
        .iter()
        .find(|r| r.origin == RefinementOrigin::MatchedParent)
        .unwrap();
    assert_eq!(matched.established.id, parent_id);
    assert_eq!(
        matched.established.resolution.location,
        DimensionResolution::Determined,
        "matched parent must advance location from Approximate to Determined"
    );
    assert_eq!(
        matched.established.resolution.extent,
        DimensionResolution::Approximate,
        "matched parent must advance extent from Open to Approximate"
    );
    assert_eq!(
        matched.established.resolution.structure,
        DimensionResolution::Open,
        "matched parent must keep unresolved dimensions Open"
    );

    let discovered = out
        .iter()
        .find(|r| r.origin == RefinementOrigin::Discovered)
        .unwrap();
    assert_eq!(
        discovered.established.resolution, child_refined_state,
        "discovered peer must carry its truthful partial resolution state, not all-Determined"
    );
    assert_ne!(
        discovered.established.resolution,
        ResolutionState::determined()
    );

    // Verify identical behavior on 2D locus refinement.
    let volcano_id = Id::from_name("coarse-volcano");
    let established_2d =
        vec![
            Established::generated(volcano_id, Locus::within([1_000., 1_000.], 500.))
                .with_resolution(parent_state),
        ];
    let locus_cb = LocusRefineCallbacks {
        parent_locus: &|l: &Locus| *l,
        cand_point: &|p: &Point| *p,
        on_match: &|_, &pt| RefinedSubject::new(Locus::exact(pt), child_refined_state),
        on_retain: &|p| Some(RefinedSubject::new(p.subject, p.resolution)),
        on_discover: &|_, &pt| RefinedSubject::new(Locus::exact(pt), child_refined_state),
    };
    let out_2d = refine_locus_commitments(
        &k,
        RefineScope {
            lineage,
            scope_id: Id::from_name("arc"),
            tag: "volcano",
        },
        &established_2d,
        &[[1_080., 1_000.], [6_000., 6_000.]],
        100.,
        &locus_cb,
    )
    .unwrap();
    let m2 = out_2d
        .iter()
        .find(|r| r.origin == RefinementOrigin::MatchedParent)
        .unwrap();
    assert_eq!(
        m2.established.resolution.location,
        DimensionResolution::Determined
    );
    assert_eq!(
        m2.established.resolution.structure,
        DimensionResolution::Open
    );
    let d2 = out_2d
        .iter()
        .find(|r| r.origin == RefinementOrigin::Discovered)
        .unwrap();
    assert_eq!(
        d2.established.resolution.structure,
        DimensionResolution::Open
    );
    assert_eq!(
        d2.established.resolution.composition,
        DimensionResolution::Open
    );
}

#[test]
fn unified_remainder_contract_discounts_across_two_passes_in_course_network_and_region() {
    let k = NativeGeos::new(0.01).unwrap();

    // --- 1. Course two-pass remainder (CourseRemainder) ---
    let river = Id::from_name("two-pass-river");
    let pts: Vec<Point> = (0..=40).map(|i| [i as f64 * 500., 0.]).collect();
    let profile = CourseProfile::from_points(&k, river, pts).unwrap().unwrap();
    let initial_course_rem = CourseRemainder::new(
        vec![CourseSwath::whole(
            CourseInterval::new(river, 0., 20_000., 20_000.),
            2.0,
            "escarpment",
        )],
        vec![],
    );
    let pass1_course_rule = CourseRule {
        probe: &|p, _| Ok((p[0] - 6_000.).abs() < 600.),
        decide: &|opp, _| {
            opp.local_evidence.then(|| CourseOutcome {
                outcome: "pass1-fall",
                half_span_m: 600.,
                priority: opp.residual_intensity,
                accounting_weight: 0.95,
                accounting_margin_m: 800.,
                shaping: vec![],
            })
        },
    };
    let c_pass1 = realize_along_course(
        &k,
        &profile,
        &initial_course_rem,
        &pass1_course_rule,
        CourseRealizeSpec {
            sample_step_m: 400.,
            spacing: Spacing::new(3_000., 0.2),
            min_residual_intensity: 0.5,
        },
        Chance::for_seed(11, "course-pass1"),
    )
    .unwrap();
    assert_eq!(c_pass1.realized.len(), 1);
    assert_eq!(c_pass1.remainder.accounted.len(), 1);
    assert_eq!(
        c_pass1.remainder.swaths[0].accounting,
        PopulationAccounting::UnresolvedRemainder
    );
    // Exact spatial discounting preserved in remainder: near 6 km is suppressed, 14 km stays full!
    assert!(c_pass1.remainder.residual_at(river, 6_000.) < 0.2);
    assert!(c_pass1.remainder.residual_at(river, 14_000.) > 1.8);

    // Pass 2 probes BOTH 6 km (already realized) and 14 km (unconsumed gap): ONLY 14 km realizes!
    let pass2_course_rule = CourseRule {
        probe: &|p, _| Ok((p[0] - 6_000.).abs() < 600. || (p[0] - 14_000.).abs() < 600.),
        decide: &|opp, _| {
            opp.local_evidence.then(|| CourseOutcome {
                outcome: "pass2-fall",
                half_span_m: 400.,
                priority: opp.residual_intensity,
                accounting_weight: 0.9,
                accounting_margin_m: 500.,
                shaping: vec![],
            })
        },
    };
    let c_pass2 = realize_along_course(
        &k,
        &profile,
        &c_pass1.remainder,
        &pass2_course_rule,
        CourseRealizeSpec {
            sample_step_m: 300.,
            spacing: Spacing::new(2_000., 0.2),
            min_residual_intensity: 0.5,
        },
        Chance::for_seed(12, "course-pass2"),
    )
    .unwrap();
    assert_eq!(c_pass2.realized.len(), 1);
    assert!((c_pass2.realized[0].peak_station_m - 14_000.).abs() < 800.);
    assert_eq!(c_pass2.remainder.accounted.len(), 2);

    // --- 2. Network two-pass remainder (SiteRemainder) ---
    let faults = vec![
        line(&[[0., 5_000.], [10_000., 5_000.]]),
        line(&[[3_000., 0.], [3_000., 10_000.]]),
        line(&[[8_000., 0.], [8_000., 10_000.]]),
    ];
    let net_swath = NetworkSwath::whole(|_: Point| Ok(0.7), "rift");
    let net_rule_pass1 = NetworkRule {
        probe: &|p, at_junc| Ok(at_junc && p[0] < 5_000.),
        decide: &|opp, _| {
            opp.local_evidence.then(|| {
                let body = diamond_body(opp.position, 600., 400.);
                SiteOutcome {
                    outcome: "pass1-vent",
                    footprint: body.geometry.clone(),
                    characteristic_size_m: body.characteristic_m,
                    priority: opp.residual_intensity,
                    accounting_weight: 0.95,
                    accounting_falloff_m: 800.,
                    shaping: vec![GroundShaping::BuildEdifice {
                        footprint: body,
                        summit: Locus::exact(opp.position),
                        height_m: 200.,
                        crater: None,
                    }],
                }
            })
        },
    };
    let n_pass1 = realize_along_network(
        NetworkGround {
            kernel: &k,
            lines: &faults,
        },
        &net_swath,
        &SiteRemainder::default(),
        &net_rule_pass1,
        NetworkRealizeSpec {
            step_m: 400.,
            spacing: Spacing::new(2_000., 0.2),
            junction_radius_m: 350.,
            junction_boost: 2.0,
            min_residual_intensity: 0.9,
        },
        Chance::for_seed(21, "net-pass1"),
    )
    .unwrap();
    assert_eq!(n_pass1.realized.len(), 1);
    assert_eq!(n_pass1.remainder.accounted.len(), 1);
    assert_eq!(
        n_pass1.remainder.accounting,
        PopulationAccounting::UnresolvedRemainder
    );

    // Pass 2 allows ALL junctions; junction at (3000, 5000) is discounted by Pass 1's remainder,
    // so ONLY the unconsumed junction at (8000, 5000) realizes!
    let net_rule_pass2 = NetworkRule {
        probe: &|_, at_junc| Ok(at_junc),
        decide: &|opp, _| {
            opp.local_evidence.then(|| {
                let body = diamond_body(opp.position, 500., 350.);
                SiteOutcome {
                    outcome: "pass2-vent",
                    footprint: body.geometry.clone(),
                    characteristic_size_m: body.characteristic_m,
                    priority: opp.residual_intensity,
                    accounting_weight: 0.9,
                    accounting_falloff_m: 600.,
                    shaping: vec![],
                }
            })
        },
    };
    let n_pass2 = realize_along_network(
        NetworkGround {
            kernel: &k,
            lines: &faults,
        },
        &net_swath,
        &n_pass1.remainder,
        &net_rule_pass2,
        NetworkRealizeSpec {
            step_m: 400.,
            spacing: Spacing::new(2_000., 0.2),
            junction_radius_m: 350.,
            junction_boost: 2.0,
            min_residual_intensity: 0.9,
        },
        Chance::for_seed(22, "net-pass2"),
    )
    .unwrap();
    assert_eq!(n_pass2.realized.len(), 1);
    assert!((n_pass2.realized[0].position[0] - 8_000.).abs() < 450.);
    assert_eq!(n_pass2.remainder.accounted.len(), 2);

    // --- 3. Region two-pass remainder (SiteRemainder) ---
    let basin = poly_rect(0., 0., 10_000., 10_000.);
    let pot = Potential::new(|_: Point| Ok(1.0));
    let reg_rule_pass1 = RegionRule {
        probe: &|p| Ok(p[0] < 4_000.),
        decide: &|opp, _| {
            opp.local_evidence.then(|| {
                let body = diamond_body(opp.position, 1_400., 1_200.);
                SiteOutcome {
                    outcome: "pass1-feature",
                    footprint: body.geometry,
                    characteristic_size_m: body.characteristic_m,
                    priority: opp.residual_intensity,
                    accounting_weight: 0.95,
                    accounting_falloff_m: 1_000.,
                    shaping: vec![],
                }
            })
        },
    };
    let r_pass1 = realize_potential_in_region(
        RegionGround {
            kernel: &k,
            area: &basin,
        },
        &pot,
        &SiteRemainder::default(),
        &reg_rule_pass1,
        RegionRealizeSpec {
            oversample_density: 8.,
            spacing: Spacing::new(4_000., 0.1),
            min_residual_intensity: 0.5,
        },
        Chance::for_seed(31, "reg-pass1"),
    )
    .unwrap();
    assert!(!r_pass1.realized.is_empty());
    assert_eq!(r_pass1.remainder.accounted.len(), r_pass1.realized.len());

    // Pass 2 runs over the same basin with Pass 1's remainder: every Pass-2 site stays outside
    // every Pass-1 accounted footprint!
    let reg_rule_pass2 = RegionRule {
        probe: &|_| Ok(true),
        decide: &|opp, _| {
            let body = diamond_body(opp.position, 800., 600.);
            Some(SiteOutcome {
                outcome: "pass2-feature",
                footprint: body.geometry,
                characteristic_size_m: body.characteristic_m,
                priority: opp.residual_intensity,
                accounting_weight: 0.85,
                accounting_falloff_m: 500.,
                shaping: vec![],
            })
        },
    };
    let r_pass2 = realize_potential_in_region(
        RegionGround {
            kernel: &k,
            area: &basin,
        },
        &pot,
        &r_pass1.remainder,
        &reg_rule_pass2,
        RegionRealizeSpec {
            oversample_density: 8.,
            spacing: Spacing::new(3_000., 0.1),
            min_residual_intensity: 0.5,
        },
        Chance::for_seed(32, "reg-pass2"),
    )
    .unwrap();
    assert!(!r_pass2.realized.is_empty());
    for p2 in &r_pass2.realized {
        let pt = Geometry::Point {
            coordinates: Position::XY(p2.position),
        };
        for p1 in &r_pass1.remainder.accounted {
            assert!(
                k.distance(&p1.footprint, &pt).unwrap() > 100.,
                "Pass 2 must discount Pass 1 footprints rather than duplicating on top of them"
            );
        }
    }
}

#[test]
fn identity_comes_from_matched_parent_or_lineage_never_coordinate_or_clipped_station_buckets() {
    let k = NativeGeos::new(0.01).unwrap();
    let lineage = Lineage::of_world(303).refined(b"clipped-child");
    let other_lineage = Lineage::of_world(303).refined(b"other-child");
    let river = Id::from_name("clipped-river");

    // Same physical river, clipped at TWO different upstream offsets (1000 m vs 2000 m) so the
    // exact same physical waterfall lands at station 6500 m on clip A vs 5500 m on clip B!
    let parent_pts: Vec<Point> = (0..=10).map(|i| [i as f64 * 1_000., 0.]).collect();
    let parent_prof = CourseProfile::from_points(&k, river, parent_pts)
        .unwrap()
        .unwrap();
    let clip_a_pts: Vec<Point> = (1..=10).map(|i| [i as f64 * 1_000., 0.]).collect();
    let clip_b_pts: Vec<Point> = (2..=10).map(|i| [i as f64 * 1_000., 0.]).collect();
    let clip_a = CourseProfile::from_points(&k, river, clip_a_pts)
        .unwrap()
        .unwrap();
    let clip_b = CourseProfile::from_points(&k, river, clip_b_pts)
        .unwrap()
        .unwrap();

    let parent_id = Id::from_name("grand-falls");
    let parent_iv = CourseInterval::new(river, 3_800., 4_200., parent_prof.total_m());
    let remapped_a = clip_a
        .remap_interval(&k, &parent_prof, parent_iv, 100., 50.)
        .unwrap()
        .unwrap();
    let remapped_b = clip_b
        .remap_interval(&k, &parent_prof, parent_iv, 100., 50.)
        .unwrap()
        .unwrap();
    // Stations differ by 1000 m due to different clip origins!
    assert!((remapped_a.midpoint_m() - remapped_b.midpoint_m() - 1_000.).abs() < 1.);

    let cb = CourseRefineCallbacks {
        parent_interval: &|iv: &CourseInterval| *iv,
        cand_interval: &|iv: &CourseInterval| *iv,
        on_match: &|_, c| RefinedSubject::new(*c, ResolutionState::determined()),
        on_retain: &|p| Some(RefinedSubject::new(p.subject, p.resolution)),
        on_discover: &|_, c| RefinedSubject::new(*c, ResolutionState::determined()),
    };
    let out_a = refine_course_commitments(
        RefineScope {
            lineage,
            scope_id: river,
            tag: "waterfall",
        },
        &[Established::generated(parent_id, remapped_a)],
        &[
            remapped_a,
            CourseInterval::new(river, 6_300., 6_700., clip_a.total_m()),
        ],
        &cb,
    );
    let out_b = refine_course_commitments(
        RefineScope {
            lineage,
            scope_id: river,
            tag: "waterfall",
        },
        &[Established::generated(parent_id, remapped_b)],
        &[
            remapped_b,
            CourseInterval::new(river, 5_300., 5_700., clip_b.total_m()),
        ],
        &cb,
    );
    let disc_a = out_a
        .iter()
        .find(|r| r.origin == RefinementOrigin::Discovered)
        .unwrap();
    let disc_b = out_b
        .iter()
        .find(|r| r.origin == RefinementOrigin::Discovered)
        .unwrap();
    assert_eq!(
        disc_a.established.id, disc_b.established.id,
        "discovery ID must depend on Lineage + ordinal, NOT clipped-line station offset"
    );

    // 2D `decompose_complex`: shifting a constituent across a round coordinate edge (4999.9 -> 5000.1)
    // keeps its matched parent identity, and new members derive from Lineage!
    let whole_id = Id::from_name("caldera-complex");
    let existing_vent_id = Id::from_name("east-vent");
    let existing = vec![Established::generated(
        existing_vent_id,
        Locus::within([4_999.9, 5_000.0], 100.),
    )];
    let frame = Bounds(0., 0., 10_000., 10_000.);
    let members = decompose_complex(
        &k,
        DecomposeSpec {
            lineage,
            whole_id,
            tag: "vent",
            frame,
            min_separation_m: 200.,
            snap_tolerance_m: 100.,
        },
        &existing,
        vec![
            ("east-shifted", [5_000.1, 5_000.0]),
            ("south-new", [5_000., 2_000.]),
        ],
        |d| d.1,
    )
    .unwrap();
    assert_eq!(members.len(), 2);
    let east = members.iter().find(|m| m.data.0 == "east-shifted").unwrap();
    let south = members.iter().find(|m| m.data.0 == "south-new").unwrap();
    assert_eq!(
        east.id, existing_vent_id,
        "crossing a coordinate bucket edge must not mint a new ID for a matched constituent"
    );

    // Same lineage with slightly moved new constituent -> same lineage ID; different lineage -> different ID.
    let members_moved = decompose_complex(
        &k,
        DecomposeSpec {
            lineage,
            whole_id,
            tag: "vent",
            frame,
            min_separation_m: 200.,
            snap_tolerance_m: 100.,
        },
        &existing,
        vec![
            ("east-shifted", [5_000.1, 5_000.0]),
            ("south-new", [5_001.2, 2_000.3]),
        ],
        |d| d.1,
    )
    .unwrap();
    let south_moved = members_moved
        .iter()
        .find(|m| m.data.0 == "south-new")
        .unwrap();
    assert_eq!(south.id, south_moved.id);

    let members_other_lineage = decompose_complex(
        &k,
        DecomposeSpec {
            lineage: other_lineage,
            whole_id,
            tag: "vent",
            frame,
            min_separation_m: 200.,
            snap_tolerance_m: 100.,
        },
        &existing,
        vec![
            ("east-shifted", [5_000.1, 5_000.0]),
            ("south-new", [5_000., 2_000.]),
        ],
        |d| d.1,
    )
    .unwrap();
    let south_other = members_other_lineage
        .iter()
        .find(|m| m.data.0 == "south-new")
        .unwrap();
    assert_ne!(south.id, south_other.id);
}

#[test]
fn kernel_geometry_continuous_sampling_and_non_circular_shaping_and_discounting() {
    let k = NativeGeos::new(0.01).unwrap();

    // 1. Elongated asymmetric AccountedFootprint polygon discounts along its real shape (not a circle).
    // Ridge footprint spans x in [2000, 8000], y in [4800, 5200] (6 km x 400 m).
    let ridge_poly = poly_rect(2_000., 4_800., 8_000., 5_200.);
    let acc = AccountedFootprint::new(ridge_poly.clone(), 2_000., 300., 0.95);
    // Point A is 2500 m east of centroid (7500, 5000) -> INSIDE the elongated polygon!
    // Point B is 2500 m north of centroid (5000, 7500) -> 2300 m OUTSIDE the narrow side!
    let res_along =
        discount_footprints(&k, 1.0, [7_500., 5_000.], std::slice::from_ref(&acc)).unwrap();
    let res_across =
        discount_footprints(&k, 1.0, [5_000., 7_500.], std::slice::from_ref(&acc)).unwrap();
    assert!(
        res_along < 0.1,
        "point inside elongated footprint must be heavily discounted, got {res_along}"
    );
    assert!(
        res_across > 0.99,
        "point at identical centroid radius off narrow flank must NOT be discounted, got {res_across}"
    );

    // 2. Continuous area-derived sampling in realize_in_region (zero fixed sample_count cap):
    //    4x larger physical area automatically yields proportionally more realized peers!
    let small_area = poly_rect(0., 0., 5_000., 5_000.);
    let large_area = poly_rect(0., 0., 10_000., 10_000.);
    let uniform = Distribution::whole(|_: Point| Ok(1.0), "karst");
    let rule = RegionRule {
        probe: &|_| Ok(()),
        decide: &|opp, _| {
            let body = diamond_body(opp.position, 250., 180.);
            Some(SiteOutcome {
                outcome: "sinkhole",
                footprint: body.geometry.clone(),
                characteristic_size_m: body.characteristic_m,
                priority: opp.residual_intensity,
                accounting_weight: 0.8,
                accounting_falloff_m: 150.,
                shaping: vec![GroundShaping::DepressBasin {
                    footprint: body,
                    depth_m: 22.,
                }],
            })
        },
    };
    let spec = RegionRealizeSpec {
        oversample_density: 8.,
        spacing: Spacing::new(1_500., 0.1),
        min_residual_intensity: 0.5,
    };
    let small_res = realize_in_region(
        RegionGround {
            kernel: &k,
            area: &small_area,
        },
        &uniform,
        &SiteRemainder::default(),
        &rule,
        spec,
        Chance::for_seed(41, "small-karst"),
    )
    .unwrap();
    let large_res = realize_in_region(
        RegionGround {
            kernel: &k,
            area: &large_area,
        },
        &uniform,
        &SiteRemainder::default(),
        &rule,
        spec,
        Chance::for_seed(41, "large-karst"),
    )
    .unwrap();
    assert!(
        large_res.realized.len() >= small_res.realized.len() * 2,
        "4x larger area must continuously probe & realize proportionally more peers (small={}, large={})",
        small_res.realized.len(),
        large_res.realized.len()
    );
    assert!(matches!(
        large_res.realized[0].shaping.as_slice(),
        [GroundShaping::DepressBasin { .. }]
    ));

    // 3. probe_course_swaths has NO arbitrary 4.0 intensity ceiling.
    let river = Id::from_name("extreme-escarpment");
    let pts: Vec<Point> = (0..=10).map(|i| [i as f64 * 2_000., 0.]).collect();
    let prof = CourseProfile::from_points(&k, river, pts).unwrap().unwrap();
    let extreme_drop = |p: Point| Ok((2_000. - 0.08 * p[0]).max(0.));
    let swaths = probe_course_swaths(
        &k,
        &prof,
        &extreme_drop,
        CourseSwathProbeSpec {
            sample_step_m: 500.,
            window_m: 2_000.,
            ambient_window_m: 10_000.,
            min_grade: 0.008,
            min_total_drop_m: 100.,
            merge_gap_m: 1_000.,
        },
    )
    .unwrap();
    assert_eq!(swaths.len(), 1);
    assert!(
        swaths[0].intensity > 4.0,
        "extreme escarpment swath intensity must scale continuously without a 4.0 cap, got {}",
        swaths[0].intensity
    );
}

#[test]
fn world_defers_steep_river_swath_promotes_rare_giant_and_region_generatively_realizes_peers() {
    let k = NativeGeos::new(0.01).unwrap();
    let lineage = Lineage::of_world(77);
    let river = Id::from_name("escarpment-trunk");
    let world_pts: Vec<Point> = (0..=5).map(|i| [i as f64 * 10_000., 0.]).collect();
    let world_profile = CourseProfile::from_points(&k, river, world_pts)
        .unwrap()
        .unwrap();
    let world_elev = |p: Point| Ok((800. - 0.012 * p[0]).max(100.));

    let world_swaths = probe_course_swaths(
        &k,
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
    assert_eq!(world_swaths.len(), 1);
    assert_eq!(
        world_swaths[0].accounting,
        PopulationAccounting::WholePopulation
    );
    assert_eq!(
        world_swaths[0].profile().resolution.existence,
        DimensionResolution::Open
    );

    let promoted = promote_rare_course_landmarks(
        lineage,
        "major-waterfall",
        vec![
            RareCourseCandidate {
                course: river,
                interval: CourseInterval::new(river, 11_000., 13_000., 50_000.),
                prominence: 9.5,
                subject: "Niagara".to_string(),
            },
            RareCourseCandidate {
                course: river,
                interval: CourseInterval::new(river, 30_000., 31_000., 50_000.),
                prominence: 2.0,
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

    let world_rem = CourseRemainder::new(world_swaths, promoted.accounted);
    assert!(world_rem.residual_at(river, 12_000.) < world_rem.residual_at(river, 32_000.) * 0.1);

    let fine_pts: Vec<Point> = (0..=100).map(|i| [i as f64 * 500., 0.]).collect();
    let child_profile = CourseProfile::from_points(&k, river, fine_pts)
        .unwrap()
        .unwrap();
    let child_rem = world_rem
        .remap(&k, &world_profile, &child_profile, 500., 200.)
        .unwrap();
    assert_eq!(child_rem.swaths.len(), 1);
    assert_eq!(child_rem.accounted.len(), 1);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum RegionalWaterForm {
        SingleWaterfall,
        Rapids,
    }

    let probe_rock = |p: Point, _: f64| -> Result<(f64, f64), String> {
        let caprock_jump = if (p[0] - 24_000.).abs() < 800. || (p[0] - 38_000.).abs() < 800. {
            0.75
        } else {
            0.05
        };
        Ok((0.015 + 0.04 * caprock_jump, caprock_jump))
    };
    let rule = CourseRule {
        probe: &probe_rock,
        decide: &|opp, _| {
            let (grade, caprock_jump) = *opp.local_evidence;
            if caprock_jump > 0.4 {
                let normal = [-opp.tangent[1], opp.tangent[0]];
                let crest = line(&[
                    [
                        opp.position[0] - normal[0] * 22.,
                        opp.position[1] - normal[1] * 22.,
                    ],
                    [
                        opp.position[0] + normal[0] * 22.,
                        opp.position[1] + normal[1] * 22.,
                    ],
                ]);
                let pool_center = [
                    opp.position[0] + opp.tangent[0] * 40.,
                    opp.position[1] + opp.tangent[1] * 40.,
                ];
                Some(CourseOutcome {
                    outcome: RegionalWaterForm::SingleWaterfall,
                    half_span_m: 350.,
                    priority: opp.residual_intensity * (1. + caprock_jump * 3.),
                    accounting_weight: 0.85,
                    accounting_margin_m: 600.,
                    shaping: vec![GroundShaping::StepDrop {
                        crest,
                        downstream_tangent: opp.tangent,
                        drop_m: 18.,
                        pool: Some((diamond_body(pool_center, 45., 30.), 6.)),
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
        &k,
        &child_profile,
        &child_rem,
        &rule,
        CourseRealizeSpec {
            sample_step_m: 500.,
            spacing: Spacing::new(4_000., 0.3),
            min_residual_intensity: 0.5,
        },
        Chance::for_seed(77, "regional river falls"),
    )
    .unwrap();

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
        "must realize multiple falls along one river"
    );
    assert_eq!(
        rapids.len(),
        1,
        "uniform steep stretch resolves into rapids"
    );
    assert!(realization
        .realized
        .iter()
        .all(|r| (r.peak_station_m - 12_000.).abs() > 3_000.));
    assert!(falls
        .iter()
        .all(|f| matches!(f.shaping.as_slice(), [GroundShaping::StepDrop { .. }])));
    assert_eq!(realization.remainder.accounted.len(), 4);
}

#[test]
fn course_interval_remaps_cleanly_across_clipping_and_meandering() {
    let k = NativeGeos::new(0.01).unwrap();
    let river = Id::from_name("great-river");
    let parent_pts: Vec<Point> = (0..=10).map(|i| [i as f64 * 1000., 0.]).collect();
    let parent = CourseProfile::from_points(&k, river, parent_pts)
        .unwrap()
        .unwrap();
    let parent_fall = CourseInterval::new(river, 3800., 4400., parent.total_m());

    let child_pts: Vec<Point> = (0..=50)
        .map(|i| {
            let x = 2500. + i as f64 * 100.;
            let y = ((x - 2500.) / 500.).sin() * 40.;
            [x, y]
        })
        .collect();
    let child = CourseProfile::from_points(&k, river, child_pts)
        .unwrap()
        .unwrap();

    let remapped = child
        .remap_interval(&k, &parent, parent_fall, 50., 120.)
        .unwrap()
        .expect("fall lies inside clipped child reach");
    let (mid_pt, _) = child.sample_at(&k, remapped.midpoint_m()).unwrap();
    assert!((mid_pt[0] - 4100.).abs() < 120.);

    let off_map = CourseInterval::new(river, 500., 900., parent.total_m());
    assert!(child
        .remap_interval(&k, &parent, off_map, 50., 120.)
        .unwrap()
        .is_none());
}

#[test]
fn probe_course_profile_distinguishes_drops_and_uniform_rapids() {
    let k = NativeGeos::new(0.01).unwrap();
    let river = Id::from_name("paired-drop-river");
    let pts: Vec<Point> = (0..=100).map(|i| [i as f64 * 100., 0.]).collect();
    let profile = CourseProfile::from_points(&k, river, pts).unwrap().unwrap();

    let fine_elev = |p: Point| {
        let x = p[0];
        let base = 400. - 0.002 * x;
        let drop_a = 25. / (1. + ((x - 2500.) / 55.).exp());
        let drop_b = 50. / (1. + ((x - 7500.) / 45.).exp());
        Ok(base + drop_a + drop_b)
    };
    let spec = CourseProfileSpec {
        sample_step_m: 25.,
        windows_m: vec![100., 250.],
        background_window_m: 1500.,
        min_drop_m: 10.,
        min_grade: 0.05,
        drop_contrast_ratio: 2.0,
        merge_gap_m: 300.,
    };
    let probed = probe_course_profile(&k, &profile, &fine_elev, &spec).unwrap();
    assert_eq!(probed.len(), 2);

    let uniform_steep = |p: Point| Ok(1000. - 0.08 * p[0]);
    let rapids = probe_course_profile(&k, &profile, &uniform_steep, &spec).unwrap();
    assert_eq!(rapids.len(), 1);
    assert_eq!(rapids[0].morphology, BreakMorphology::Rapids);
}

#[test]
fn crest_articulation_splits_into_multiple_arms_around_channel_island() {
    let k = NativeGeos::new(0.01).unwrap();
    let river = Id::from_name("wide-cataract");
    let profile = CourseProfile::from_points(&k, river, vec![[0., 0.], [1000., 0.]])
        .unwrap()
        .unwrap();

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
    assert_eq!(arms.len(), 2);
}

#[test]
fn delineate_potential_with_hysteresis_rejects_specks_and_preserves_dry_island() {
    let k = NativeGeos::new(0.01).unwrap();
    let area = poly_rect(0., 0., 10_000., 10_000.);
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

    assert_eq!(regions.len(), 1);
    let center = Geometry::Point {
        coordinates: Position::XY([5000., 5000.]),
    };
    let ring = Geometry::Point {
        coordinates: Position::XY([5000., 6600.]),
    };
    assert!(k
        .relation(&regions[0].geometry, &ring, Predicate::Covers)
        .unwrap());
    assert!(!k
        .relation(&regions[0].geometry, &center, Predicate::Covers)
        .unwrap());
}

#[test]
fn decompose_complex_preserves_part_of_across_partial_frame_crop() {
    let k = NativeGeos::new(0.01).unwrap();
    let complex_id = Id::from_name("great-cataract-complex");
    let drops = vec![
        ("upper-step", [1000., 1000.]),
        ("lower-step", [4500., 1000.]),
    ];
    let members = decompose_complex(
        &k,
        DecomposeSpec {
            lineage: Lineage::of_world(99).refined(b"crop"),
            whole_id: complex_id,
            tag: "step",
            frame: Bounds(3000., 0., 6000., 2000.),
            min_separation_m: 200.,
            snap_tolerance_m: 100.,
        },
        &[],
        drops,
        |d| d.1,
    )
    .unwrap();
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
    assert!(heat.capture_bounds(&k).unwrap().2 >= child_frame.0);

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
    let area = poly_rect(0., 0., 10_000., 10_000.);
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
