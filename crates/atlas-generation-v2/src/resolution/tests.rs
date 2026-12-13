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
    let stretch = CourseStretch::new(river, line(&[[10_000., 0.], [14_000., 0.]]));
    let world_falls = Established::generated(Id::from_name("niagara-falls"), stretch.clone())
        .with_resolution(coarse_course_landmark_state())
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
        .with_role(stretch.to_named_role("reach-stretch"))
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
}

#[test]
fn radius_test_separates_locus_influence_and_spacing() {
    let k = NativeGeos::new(0.01).unwrap();
    let locus = Locus::within([1000., 2000.], 500.);
    assert_eq!(locus.capture_bounds(), Bounds(500., 1500., 1500., 2500.));
    assert!(locus.accepts(&k, [1300., 2000.], 10.).unwrap());
    assert!(!locus.accepts(&k, [1600., 2000.], 10.).unwrap());

    let inf = Influence::new(
        Id::from_name("off-map-volcano"),
        Geometry::Point {
            coordinates: Position::XY([0., 0.]),
        },
        50_000.,
        1.0,
    );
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

    // --- 1. Course stretch: parent waterfall's own peak disappears ---
    let river = Id::from_name("rim-test-river");
    let parent_fall_id = Id::from_name("old-falls");
    let established_course = vec![Established::generated(
        parent_fall_id,
        CourseStretch::new(river, line(&[[1_000., 0.], [4_000., 0.]])),
    )];
    // Two neighbors remain: one on the far outer rim [3_600..4_000] (midpoint 3_800, outside the
    // parent's central core [1_750..3_250]) and one across a gap [4_300..4_700].
    let course_cands = vec![
        CourseStretch::new(river, line(&[[3_600., 0.], [4_000., 0.]])),
        CourseStretch::new(river, line(&[[4_300., 0.], [4_700., 0.]])),
    ];
    let course_cb = CourseRefineCallbacks {
        parent_stretch: &|s: &CourseStretch| s.clone(),
        cand_stretch: &|s: &CourseStretch| s.clone(),
        on_match: &|_, c| RefinedSubject::new(c.clone(), ResolutionState::determined()),
        on_retain: &|p| Some(RefinedSubject::new(p.subject.clone(), p.resolution)),
        on_discover: &|_, c| RefinedSubject::new(c.clone(), coarse_course_landmark_state()),
    };
    let course_out = refine_course_commitments(
        &k,
        RefineScope {
            lineage,
            scope_id: river,
            tag: "waterfall",
        },
        &established_course,
        &course_cands,
        StretchTolerance {
            snap_m: 150.,
            corridor_m: 200.,
        },
        &course_cb,
    )
    .unwrap();
    let retained = course_out
        .iter()
        .find(|r| r.established.id == parent_fall_id)
        .expect("parent waterfall must be retained in place");
    assert_eq!(retained.origin, RefinementOrigin::RetainedParent);
    assert_eq!(
        course_out
            .iter()
            .filter(|r| r.origin == RefinementOrigin::Discovered)
            .count(),
        2,
        "rim and gap neighbors must become fresh discoveries, never stealing parent ID"
    );

    // --- 2. 2D Loci (volcano / ward): outer-rim and off-site neighbors cannot steal parent name ---
    let scope_id = Id::from_name("volcanic-province");
    let approx_volcano_id = Id::from_name("mount-cinder");
    let pinned_ward_id = Id::from_name("sanctuary-ward");
    let established_sites = vec![
        Established::generated(approx_volcano_id, Locus::within([5_000., 5_000.], 1_000.)),
        Established::pinned(pinned_ward_id, Locus::exact([9_000., 5_000.])),
    ];
    let locus_cb = LocusRefineCallbacks {
        parent_locus: &|l: &Locus| *l,
        cand_point: &|p: &Point| *p,
        on_match: &|_, &pt| RefinedSubject::new(Locus::exact(pt), ResolutionState::determined()),
        on_retain: &|p| Some(RefinedSubject::new(p.subject, p.resolution)),
        on_discover: &|_, &pt| RefinedSubject::new(Locus::exact(pt), coarse_site_landmark_state()),
    };
    let site_out = refine_locus_commitments(
        &k,
        RefineScope {
            lineage,
            scope_id,
            tag: "site",
        },
        &established_sites,
        &[[5_700., 5_000.], [9_260., 5_000.]],
        150.,
        &locus_cb,
    )
    .unwrap();
    for parent_id in [approx_volcano_id, pinned_ward_id] {
        let entry = site_out
            .iter()
            .find(|r| r.established.id == parent_id)
            .unwrap();
        assert_eq!(entry.origin, RefinementOrigin::RetainedParent);
    }
    assert_eq!(
        site_out
            .iter()
            .filter(|r| r.origin == RefinementOrigin::Discovered)
            .count(),
        2
    );

    // Genuine settling inside core / snap tolerance matches cleanly.
    let matched_out = refine_locus_commitments(
        &k,
        RefineScope {
            lineage,
            scope_id,
            tag: "site",
        },
        &established_sites,
        &[[5_250., 5_000.], [9_040., 5_000.]],
        150.,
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

    let established = vec![Established::generated(
        parent_id,
        CourseStretch::new(river, line(&[[2_000., 0.], [3_000., 0.]])),
    )
    .with_resolution(coarse_course_landmark_state())];

    let child_state = ResolutionState {
        existence: DimensionResolution::Determined,
        location: DimensionResolution::Determined,
        extent: DimensionResolution::Approximate,
        structure: DimensionResolution::Open,
        composition: DimensionResolution::Open,
        relationships: DimensionResolution::Determined,
    };
    let cb = CourseRefineCallbacks {
        parent_stretch: &|s: &CourseStretch| s.clone(),
        cand_stretch: &|s: &CourseStretch| s.clone(),
        on_match: &|_, c| RefinedSubject::new(c.clone(), child_state),
        on_retain: &|p| Some(RefinedSubject::new(p.subject.clone(), p.resolution)),
        on_discover: &|_, c| RefinedSubject::new(c.clone(), child_state),
    };
    let out = refine_course_commitments(
        &k,
        RefineScope {
            lineage,
            scope_id: river,
            tag: "falls",
        },
        &established,
        &[
            CourseStretch::new(river, line(&[[2_350., 0.], [2_650., 0.]])),
            CourseStretch::new(river, line(&[[7_200., 0.], [7_500., 0.]])),
        ],
        StretchTolerance {
            snap_m: 100.,
            corridor_m: 150.,
        },
        &cb,
    )
    .unwrap();

    let matched = out
        .iter()
        .find(|r| r.origin == RefinementOrigin::MatchedParent)
        .unwrap();
    assert_eq!(matched.established.id, parent_id);
    assert_eq!(
        matched.established.resolution.location,
        DimensionResolution::Determined
    );
    assert_eq!(
        matched.established.resolution.extent,
        DimensionResolution::Approximate
    );
    assert_eq!(
        matched.established.resolution.structure,
        DimensionResolution::Open
    );

    let discovered = out
        .iter()
        .find(|r| r.origin == RefinementOrigin::Discovered)
        .unwrap();
    assert_eq!(discovered.established.resolution, child_state);
    assert_ne!(
        discovered.established.resolution,
        ResolutionState::determined()
    );
}

#[test]
fn unified_remainder_excludes_prior_passes_in_course_network_and_region() {
    let k = NativeGeos::new(0.01).unwrap();

    // --- 1. Course two-pass remainder ---
    let river = Id::from_name("two-pass-river");
    let river_line = line(&[[0., 0.], [20_000., 0.]]);
    let swaths = vec![CourseSwath::whole(
        CourseStretch::new(river, river_line.clone()),
        2.0,
        "escarpment",
    )];
    let pass1_rule = CourseRule {
        probe: &|p| Ok((p[0] - 6_000.).abs() < 600.),
        decide: &|opp, _| {
            opp.local_evidence.then(|| CourseOutcome {
                outcome: "pass1-fall",
                half_span_m: 600.,
                clearance_m: 1_200.,
                priority: opp.swath_strength,
                shaping: vec![],
            })
        },
    };
    let c1 = realize_along_course(
        CourseGround {
            kernel: &k,
            course: river,
            line: &river_line,
        },
        &swaths,
        &Remainder::default(),
        &pass1_rule,
        CourseRealizeSpec {
            sample_step_m: 400.,
            swath_corridor_m: 200.,
            spacing: Spacing::new(3_000., 0.2),
            min_swath_strength: 0.5,
        },
        Chance::for_seed(11, "course-pass1"),
    )
    .unwrap();
    assert_eq!(c1.realized.len(), 1);
    assert_eq!(c1.remainder.occupied.len(), 1);
    assert_eq!(
        c1.remainder.accounting,
        PopulationAccounting::UnresolvedRemainder
    );
    assert!(c1.remainder.claims_point(&k, [6_000., 0.]).unwrap());
    assert!(!c1.remainder.claims_point(&k, [14_000., 0.]).unwrap());

    let pass2_rule = CourseRule {
        probe: &|p| Ok((p[0] - 6_000.).abs() < 600. || (p[0] - 14_000.).abs() < 600.),
        decide: &|opp, _| {
            opp.local_evidence.then(|| CourseOutcome {
                outcome: "pass2-fall",
                half_span_m: 400.,
                clearance_m: 800.,
                priority: opp.swath_strength,
                shaping: vec![],
            })
        },
    };
    let c2 = realize_along_course(
        CourseGround {
            kernel: &k,
            course: river,
            line: &river_line,
        },
        &swaths,
        &c1.remainder,
        &pass2_rule,
        CourseRealizeSpec {
            sample_step_m: 300.,
            swath_corridor_m: 200.,
            spacing: Spacing::new(2_000., 0.2),
            min_swath_strength: 0.5,
        },
        Chance::for_seed(12, "course-pass2"),
    )
    .unwrap();
    assert_eq!(c2.realized.len(), 1);
    assert!((c2.realized[0].position[0] - 14_000.).abs() < 800.);
    assert_eq!(c2.remainder.occupied.len(), 2);

    // --- 2. Network two-pass remainder ---
    let faults = vec![
        line(&[[0., 5_000.], [10_000., 5_000.]]),
        line(&[[3_000., 0.], [3_000., 10_000.]]),
        line(&[[8_000., 0.], [8_000., 10_000.]]),
    ];
    let net_swath = NetworkSwath::whole(|_: Point| Ok(0.7), "rift");
    let net_pass1 = NetworkRule {
        probe: &|p, at_junc| Ok(at_junc && p[0] < 5_000.),
        decide: &|opp, _| {
            opp.local_evidence.then(|| {
                let body = diamond_body(opp.position, 600., 400.);
                SiteOutcome {
                    outcome: "pass1-vent",
                    footprint: body.geometry.clone(),
                    characteristic_size_m: body.characteristic_m,
                    clearance_m: 1_000.,
                    priority: opp.strength,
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
    let n1 = realize_along_network(
        NetworkGround {
            kernel: &k,
            lines: &faults,
        },
        &net_swath,
        &Remainder::default(),
        &net_pass1,
        NetworkRealizeSpec {
            step_m: 400.,
            spacing: Spacing::new(2_000., 0.2),
            junction_radius_m: 350.,
            junction_boost: 2.0,
            min_strength: 0.9,
        },
        Chance::for_seed(21, "net-pass1"),
    )
    .unwrap();
    assert_eq!(n1.realized.len(), 1);
    assert_eq!(n1.remainder.occupied.len(), 1);

    let net_pass2 = NetworkRule {
        probe: &|_, at_junc| Ok(at_junc),
        decide: &|opp, _| {
            opp.local_evidence.then(|| {
                let body = diamond_body(opp.position, 500., 350.);
                SiteOutcome {
                    outcome: "pass2-vent",
                    footprint: body.geometry,
                    characteristic_size_m: body.characteristic_m,
                    clearance_m: 800.,
                    priority: opp.strength,
                    shaping: vec![],
                }
            })
        },
    };
    let n2 = realize_along_network(
        NetworkGround {
            kernel: &k,
            lines: &faults,
        },
        &net_swath,
        &n1.remainder,
        &net_pass2,
        NetworkRealizeSpec {
            step_m: 400.,
            spacing: Spacing::new(2_000., 0.2),
            junction_radius_m: 350.,
            junction_boost: 2.0,
            min_strength: 0.9,
        },
        Chance::for_seed(22, "net-pass2"),
    )
    .unwrap();
    assert_eq!(n2.realized.len(), 1);
    assert!((n2.realized[0].position[0] - 8_000.).abs() < 450.);

    // --- 3. Region two-pass remainder ---
    let basin = poly_rect(0., 0., 10_000., 10_000.);
    let pot = Potential::new(|_: Point| Ok(1.0));
    let reg_pass1 = RegionRule {
        probe: &|p| Ok(p[0] < 4_000.),
        decide: &|opp, _| {
            opp.local_evidence.then(|| {
                let body = diamond_body(opp.position, 1_400., 1_200.);
                SiteOutcome {
                    outcome: "pass1-feature",
                    footprint: body.geometry,
                    characteristic_size_m: body.characteristic_m,
                    clearance_m: 600.,
                    priority: opp.strength,
                    shaping: vec![],
                }
            })
        },
    };
    let r1 = realize_potential_in_region(
        RegionGround {
            kernel: &k,
            area: &basin,
        },
        &pot,
        &Remainder::default(),
        &reg_pass1,
        RegionRealizeSpec {
            oversample_density: 8.,
            spacing: Spacing::new(4_000., 0.1),
            min_strength: 0.5,
        },
        Chance::for_seed(31, "reg-pass1"),
    )
    .unwrap();
    assert!(!r1.realized.is_empty());

    let reg_pass2 = RegionRule {
        probe: &|_| Ok(true),
        decide: &|opp, _| {
            let body = diamond_body(opp.position, 800., 600.);
            Some(SiteOutcome {
                outcome: "pass2-feature",
                footprint: body.geometry,
                characteristic_size_m: body.characteristic_m,
                clearance_m: 400.,
                priority: opp.strength,
                shaping: vec![],
            })
        },
    };
    let r2 = realize_potential_in_region(
        RegionGround {
            kernel: &k,
            area: &basin,
        },
        &pot,
        &r1.remainder,
        &reg_pass2,
        RegionRealizeSpec {
            oversample_density: 8.,
            spacing: Spacing::new(3_000., 0.1),
            min_strength: 0.5,
        },
        Chance::for_seed(32, "reg-pass2"),
    )
    .unwrap();
    assert!(!r2.realized.is_empty());
    for p2 in &r2.realized {
        for occ in &r1.remainder.occupied {
            assert!(k.distance(&occ.footprint, &p2.footprint).unwrap() > occ.clearance_m);
        }
    }
}

#[test]
fn identity_comes_from_matched_parent_or_lineage_never_coordinates() {
    let k = NativeGeos::new(0.01).unwrap();
    let lineage = Lineage::of_world(303).refined(b"clipped-child");
    let other_lineage = Lineage::of_world(303).refined(b"other-child");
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
    let east = members.iter().find(|m| m.data.0 == "east-shifted").unwrap();
    let south = members.iter().find(|m| m.data.0 == "south-new").unwrap();
    assert_eq!(east.id, existing_vent_id);

    // Slightly moving the new constituent keeps its lineage ID; a different lineage mints a new ID.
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
    assert_eq!(
        south.id,
        members_moved
            .iter()
            .find(|m| m.data.0 == "south-new")
            .unwrap()
            .id
    );

    let members_other = decompose_complex(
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
    assert_ne!(
        south.id,
        members_other
            .iter()
            .find(|m| m.data.0 == "south-new")
            .unwrap()
            .id
    );
}

#[test]
fn kernel_geometry_continuous_sampling_and_non_circular_exclusion_and_shaping() {
    let k = NativeGeos::new(0.01).unwrap();

    // Elongated asymmetric Occupied polygon excludes along its real shape (not a circle).
    let ridge_poly = poly_rect(2_000., 4_800., 8_000., 5_200.);
    let rem = Remainder::new(vec![Occupied::new(ridge_poly, 200.)]);
    assert!(rem.claims_point(&k, [7_500., 5_000.]).unwrap());
    assert!(!rem.claims_point(&k, [5_000., 7_500.]).unwrap());

    // Continuous area-derived sampling in realize_in_region (no fixed sample_count).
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
                clearance_m: 150.,
                priority: opp.strength,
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
        min_strength: 0.5,
    };
    let small_res = realize_in_region(
        RegionGround {
            kernel: &k,
            area: &small_area,
        },
        &uniform,
        &Remainder::default(),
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
        &Remainder::default(),
        &rule,
        spec,
        Chance::for_seed(41, "large-karst"),
    )
    .unwrap();
    assert!(large_res.realized.len() >= small_res.realized.len() * 2);
    assert!(matches!(
        large_res.realized[0].shaping.as_slice(),
        [GroundShaping::DepressBasin { .. }]
    ));

    // probe_course_swaths has no arbitrary 4.0 ceiling.
    let river = Id::from_name("extreme-escarpment");
    let pts: Vec<Point> = (0..=10).map(|i| [i as f64 * 2_000., 0.]).collect();
    let swaths = probe_course_swaths(
        &k,
        river,
        &line(&pts),
        &|p: Point| Ok((2_000. - 0.08 * p[0]).max(0.)),
        CourseSwathProbeSpec {
            sample_step_m: 500.,
            window_m: 2_000.,
            min_grade: 0.008,
            min_total_drop_m: 100.,
            merge_gap_m: 1_000.,
        },
    )
    .unwrap();
    assert_eq!(swaths.len(), 1);
    assert!(swaths[0].strength > 4.0);
}

#[test]
fn world_defers_steep_swath_and_clipped_meandering_region_realizes_competing_peers() {
    let k = NativeGeos::new(0.01).unwrap();
    let lineage = Lineage::of_world(77);
    let river = Id::from_name("escarpment-trunk");
    let world_line = line(
        &(0..=5)
            .map(|i| [i as f64 * 10_000., 0.])
            .collect::<Vec<_>>(),
    );
    let world_elev = |p: Point| Ok((800. - 0.012 * p[0]).max(100.));

    // 1. World defers ordinary falls as a 2D CourseSwath and promotes only the rare giant.
    let world_swaths = probe_course_swaths(
        &k,
        river,
        &world_line,
        &world_elev,
        CourseSwathProbeSpec {
            sample_step_m: 2_500.,
            window_m: 10_000.,
            min_grade: 0.008,
            min_total_drop_m: 100.,
            merge_gap_m: 5_000.,
        },
    )
    .unwrap();
    assert_eq!(world_swaths.len(), 1);

    let promoted = promote_rare_landmarks(
        &k,
        lineage,
        "major-waterfall",
        vec![
            RareLandmarkCandidate {
                scope: river,
                footprint: line(&[[11_000., 0.], [13_000., 0.]]),
                prominence: 9.5,
                subject: "Niagara".to_string(),
            },
            RareLandmarkCandidate {
                scope: river,
                footprint: line(&[[30_000., 0.], [31_000., 0.]]),
                prominence: 2.0,
                subject: "Ordinary".to_string(),
            },
        ],
        coarse_course_landmark_state(),
        RarePromotionSpec {
            min_prominence: 7.0,
            min_separation_m: 15_000.,
            clearance_m: 2_000.,
        },
    )
    .unwrap();
    assert_eq!(promoted.landmarks.len(), 1);
    assert_eq!(promoted.landmarks[0].subject, "Niagara");

    // 2. Clipped AND meandering child river consumes the parent 2D swath directly—zero 1D
    //    station remapping!
    let child_pts: Vec<Point> = (0..=80)
        .map(|i| {
            let x = 5_000. + i as f64 * 500.;
            let y = ((x - 5_000.) / 1_500.).sin() * 90.;
            [x, y]
        })
        .collect();
    let child_line = line(&child_pts);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum WaterForm {
        SingleWaterfall,
        Rapids,
    }

    let rule = CourseRule {
        probe: &|p| {
            let caprock = if (p[0] - 24_000.).abs() < 800. || (p[0] - 38_000.).abs() < 800. {
                0.75
            } else {
                0.05
            };
            Ok((0.015 + 0.04 * caprock, caprock))
        },
        decide: &|opp, _| {
            let (grade, caprock) = *opp.local_evidence;
            if caprock > 0.4 {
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
                Some(CourseOutcome {
                    outcome: WaterForm::SingleWaterfall,
                    half_span_m: 350.,
                    clearance_m: 800.,
                    priority: opp.swath_strength * (1. + caprock * 3.),
                    shaping: vec![GroundShaping::StepDrop {
                        crest,
                        downstream_tangent: opp.tangent,
                        drop_m: 18.,
                        pool: Some((diamond_body(opp.position, 45., 30.), 6.)),
                    }],
                })
            } else if grade >= 0.012 && (opp.position[0] - 31_000.).abs() < 1_500. {
                Some(CourseOutcome {
                    outcome: WaterForm::Rapids,
                    half_span_m: 1_200.,
                    clearance_m: 600.,
                    priority: opp.swath_strength,
                    shaping: vec![],
                })
            } else {
                None
            }
        },
    };
    let realization = realize_along_course(
        CourseGround {
            kernel: &k,
            course: river,
            line: &child_line,
        },
        &world_swaths,
        &Remainder::new(promoted.occupied),
        &rule,
        CourseRealizeSpec {
            sample_step_m: 500.,
            swath_corridor_m: 250.,
            spacing: Spacing::new(4_000., 0.3),
            min_swath_strength: 0.5,
        },
        Chance::for_seed(77, "regional falls"),
    )
    .unwrap();

    let falls: Vec<_> = realization
        .realized
        .iter()
        .filter(|r| r.outcome == WaterForm::SingleWaterfall)
        .collect();
    let rapids: Vec<_> = realization
        .realized
        .iter()
        .filter(|r| r.outcome == WaterForm::Rapids)
        .collect();
    assert_eq!(falls.len(), 2);
    assert_eq!(rapids.len(), 1);
    assert!(realization
        .realized
        .iter()
        .all(|r| (r.position[0] - 12_000.).abs() > 2_500.));
    assert!(falls
        .iter()
        .all(|f| matches!(f.shaping.as_slice(), [GroundShaping::StepDrop { .. }])));
    assert_eq!(realization.remainder.occupied.len(), 4);
}

#[test]
fn probe_course_profile_distinguishes_drops_and_uniform_rapids() {
    let k = NativeGeos::new(0.01).unwrap();
    let river = Id::from_name("paired-drop-river");
    let river_line = line(&(0..=100).map(|i| [i as f64 * 100., 0.]).collect::<Vec<_>>());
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
    let probed = probe_course_profile(&k, river, &river_line, &fine_elev, &spec).unwrap();
    assert_eq!(probed.len(), 2);

    let rapids =
        probe_course_profile(&k, river, &river_line, &|p| Ok(1000. - 0.08 * p[0]), &spec).unwrap();
    assert_eq!(rapids.len(), 1);
    assert_eq!(rapids[0].morphology, BreakMorphology::Rapids);
}

#[test]
fn crest_articulation_splits_into_multiple_arms_around_channel_island() {
    let k = NativeGeos::new(0.01).unwrap();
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

    let arms = articulate_course_crest(&k, &channel, [500., 0.], [1., 0.], 150.).unwrap();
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
        vec![
            ("upper-step", [1000., 1000.]),
            ("lower-step", [4500., 1000.]),
        ],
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
    let heat = Influence::new(
        volcano_id,
        Geometry::Point {
            coordinates: Position::XY([-2000., 5000.]),
        },
        6000.,
        0.9,
    );
    assert!(heat.capture_bounds(&k).unwrap().2 >= 0.);

    let outcomes = manifest_from(
        &k,
        &[heat],
        &[
            (Id::from_name("valley-spring-near"), [1500., 5000.]),
            (Id::from_name("valley-spring-far"), [9000., 5000.]),
        ],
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
    assert!((b.2 - b.0) > (b.3 - b.1) * 1.15);

    let env = generalize_envelope(&k, &[body]).unwrap().unwrap();
    assert!(k.area(&env.geometry).unwrap() > 0.);
    let gl = generalize_locus(&[([1000., 0.], 1.), ([3000., 0.], 1.)]).unwrap();
    assert!((gl.position[0] - 2000.).abs() < 1e-6);
    assert!((gl.uncertainty_m.unwrap() - 1000.).abs() < 1e-6);
}
