use super::*;
use crate::{
    chance::Chance,
    forming::Edge,
    spatial::{intersects, Point},
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{
    regions::rectangle,
    spatial::{Overlay, SpatialKernel},
    Bounds, Geometry, Id, Position,
};

#[test]
fn radius_test_separates_locus_body_influence_and_spacing() {
    let k = NativeGeos::new(0.01).unwrap();
    let p = [0., 0.];
    let r = 12_000.;
    let child_frame = Bounds(5_000., -8_000., 25_000., 8_000.);

    // 1. Locus: search uncertainty domain around p.
    let locus = Locus::within(p, r);
    assert!(locus.accepts([9_000., 0.], 1_000.));
    assert!(!locus.accepts([15_000., 0.], 1_000.));

    // 2. Body: physical edifice footprint — off-map edifice whose edge ends at x = 3 km does not
    //    intersect child_frame (starting at x = 5 km).
    let body = Body::new(rectangle(Bounds(-3_000., -3_000., 3_000., 3_000.)), 6_000.);
    assert!(!intersects(body.capture_bounds(&k).unwrap(), child_frame));

    // 3. Influence: centered outside child_frame at p = (0, 0), reach_m = 12 km extends into
    //    child_frame so off-map causes survive slicing.
    let influence = Influence::new(
        Id::from_name("volcano-heat"),
        Geometry::Point {
            coordinates: Position::XY(p),
        },
        r,
        0.9,
    );
    assert!(intersects(
        influence.capture_bounds(&k).unwrap(),
        child_frame
    ));
    assert!(influence
        .distance_within(&k, [8_000., 0.])
        .unwrap()
        .is_some());
    assert!(influence
        .distance_within(&k, [15_000., 0.])
        .unwrap()
        .is_none());

    // 4. Spacing: tighter clustering allows overlapping aprons whereas regular spacing separates.
    let regular = Spacing::new(r, 0.0);
    let clustered = Spacing::new(r, 0.7);
    assert!(clustered.min_separation(6_000., 6_000.) < regular.min_separation(6_000., 6_000.) * 0.4);
}

#[test]
fn distribution_accounting_prevents_double_counting_established_giants() {
    let k = NativeGeos::new(0.01).unwrap();
    let area = rectangle(Bounds(0., 0., 100_000., 60_000.));
    let peak_a = [25_000., 30_000.];
    let peak_b = [75_000., 30_000.];

    // Two equally strong volcanic peaks in the parent intensity field.
    let field = |p: Point| -> Result<f64, String> {
        let ga = (-0.5 * ((p[0] - peak_a[0]).powi(2) + (p[1] - peak_a[1]).powi(2)) / (9_000.0f64).powi(2)).exp();
        let gb = (-0.5 * ((p[0] - peak_b[0]).powi(2) + (p[1] - peak_b[1]).powi(2)) / (9_000.0f64).powi(2)).exp();
        Ok(ga.max(gb))
    };

    let giant_at_a = vec![AccountedFootprint {
        center: peak_a,
        radius_m: 11_000.,
        weight: 0.98,
    }];
    let whole = Distribution::whole(field, "arc-belt");
    let spec = RegionLocalizeSpec {
        sample_count: 400,
        spacing: Spacing::new(14_000., 0.1),
        threshold: 0.45,
        candidate_size_m: 8_000.,
    };
    let discovered = localize_in_region(
        &k,
        &area,
        &whole,
        &giant_at_a,
        spec,
        Chance::for_seed(42, "volcano-test"),
    )
    .unwrap();

    // Must discover the unaccounted peak at B and NEVER invent a duplicate giant on top of A.
    assert!(
        discovered
            .iter()
            .any(|pt| (pt.position[0] - peak_b[0]).hypot(pt.position[1] - peak_b[1]) < 12_000.),
        "expected discovery near unaccounted peak B, got {discovered:?}"
    );
    assert!(
        discovered
            .iter()
            .all(|pt| (pt.position[0] - peak_a[0]).hypot(pt.position[1] - peak_a[1]) > 14_000.),
        "must not invent a second giant on already-accounted peak A: {discovered:?}"
    );

    // UnresolvedRemainder leaves intensity untouched at peak_a.
    let rem = Distribution::remainder(field, "secondary-vents");
    assert!(rem.residual_at(1.0, peak_a, &giant_at_a) > 0.99);
}

#[test]
fn course_interval_remapping_survives_clipping_and_lateral_refinement() {
    let reach_id = Id::from_name("great-river");
    // Parent river runs 0..50 km along y = 0.
    let parent = CourseProfile::from_points(
        reach_id,
        vec![[0., 0.], [25_000., 0.], [50_000., 0.]],
    )
    .unwrap();
    let parent_falls = CourseInterval::new(reach_id, 21_500., 22_500., parent.total_m());

    // Child map clips the river to x = 15..35 km AND meanders laterally by ~250 m onto the valley floor.
    let child = CourseProfile::from_points(
        reach_id,
        vec![
            [15_000., 100.],
            [20_000., -180.],
            [22_000., 220.],
            [25_000., -150.],
            [35_000., 50.],
        ],
    )
    .unwrap();

    let remapped = child
        .remap_interval(&parent, parent_falls, 800.)
        .expect("interval inside child crop must remap cleanly");
    let (mid_pt, _) = child.sample_at(remapped.midpoint_m());
    // World x coordinate of the remapped falls stays anchored around x = 22 km even though
    // 15 km of upstream polyline was clipped off.
    assert!(
        (mid_pt[0] - 22_000.).abs() < 400.,
        "remapped falls shifted away from 22 km: {mid_pt:?}"
    );

    // An upstream falls at x = 5 km lies outside the child crop and maps to None.
    let outside = CourseInterval::new(reach_id, 4_500., 5_500., parent.total_m());
    assert!(child.remap_interval(&parent, outside, 800.).is_none());
}

#[test]
fn paired_drop_waterfall_counterexample_preserves_identity_and_separates_rapids() {
    let reach_id = Id::from_name("paired-drop-river");
    let profile = CourseProfile::from_points(reach_id, vec![[0., 0.], [40_000., 0.]]).unwrap();

    // Longitudinal elevation with gentle 0.002 slope plus two distinct drops:
    // - Drop A at 12,000 m: 45 m drop over ~180 m (clearly visible even at coarse sampling).
    // - Drop B at 28,000 m: 32 m sharp lip over ~45 m (smeared at coarse sampling, steeper at fine!).
    let elevation = |p: Point| -> Result<f64, String> {
        let x = p[0];
        let base = 400. - 0.002 * x;
        let drop_a = 45. / (1. + ((x - 12_000.) / 45.).exp());
        let drop_b = 32. / (1. + ((x - 28_000.) / 10.).exp());
        Ok(base + drop_a + drop_b)
    };

    // Coarse parent pass establishes one named falls at A (12 km).
    let coarse_spec = CourseProfileSpec {
        sample_step_m: 150.,
        windows_m: vec![300., 600.],
        background_window_m: 3_000.,
        min_drop_m: 35.,
        min_grade: 0.08,
        drop_contrast_ratio: 3.0,
        merge_gap_m: 500.,
    };
    let coarse_breaks = localize_along_course(&profile, &elevation, &coarse_spec).unwrap();
    assert_eq!(coarse_breaks.len(), 1, "coarse pass sees only drop A");
    assert!((coarse_breaks[0].peak_station_m - 12_000.).abs() < 300.);

    let falls_a_id = Id::from_name("named-falls-a");
    let established = vec![Established::generated(falls_a_id, coarse_breaks[0].interval)];

    // Fine child pass reveals BOTH drop A and steeper lip B.
    let fine_spec = CourseProfileSpec {
        sample_step_m: 20.,
        windows_m: vec![40., 120., 300.],
        background_window_m: 2_000.,
        min_drop_m: 12.,
        min_grade: 0.14,
        drop_contrast_ratio: 3.0,
        merge_gap_m: 400.,
    };
    let fine_breaks = localize_along_course(&profile, &elevation, &fine_spec).unwrap();
    assert_eq!(
        fine_breaks.len(),
        2,
        "fine pass must resolve both A and B distinctly: {fine_breaks:?}"
    );
    let drop_a = fine_breaks
        .iter()
        .find(|b| (b.peak_station_m - 12_000.).abs() < 400.)
        .expect("drop A present");
    let drop_b = fine_breaks
        .iter()
        .find(|b| (b.peak_station_m - 28_000.).abs() < 400.)
        .expect("drop B present");
    assert!(
        drop_b.max_grade > drop_a.max_grade,
        "B must be steeper at fine sampling (A={}, B={})",
        drop_a.max_grade,
        drop_b.max_grade
    );
    assert_ne!(drop_a.morphology, BreakMorphology::Rapids);
    assert_ne!(drop_b.morphology, BreakMorphology::Rapids);

    // Reconcile: A's established identity MUST stay on A even though B is steeper!
    let rec = reconcile(&established, &fine_breaks, |parent_iv, cand| {
        course_interval_correspondence(parent_iv, &cand.interval, 800.)
    });
    assert_eq!(rec.matched.len(), 1);
    assert_eq!(rec.matched[0].parent_id, falls_a_id);
    assert!(
        (fine_breaks[rec.matched[0].candidate_index].peak_station_m - 12_000.).abs() < 400.,
        "named falls A must stay at 12 km, never teleport to steeper drop B"
    );
    assert_eq!(rec.discovered.len(), 1);
    assert!(
        (fine_breaks[rec.discovered[0]].peak_station_m - 28_000.).abs() < 400.,
        "drop B must be discovered as a separate new occurrence"
    );

    // Uniform steep slope (constant grade 0.18, zero local contrast) classifies as Rapids.
    let uniform_steep = |p: Point| -> Result<f64, String> { Ok(10_000. - 0.18 * p[0]) };
    let rapids = localize_along_course(&profile, &uniform_steep, &fine_spec).unwrap();
    assert_eq!(rapids.len(), 1);
    assert_eq!(
        rapids[0].morphology,
        BreakMorphology::Rapids,
        "uniform steep descent must read as Rapids, not a chain of point waterfalls"
    );
}

#[test]
fn articulate_course_crest_splits_around_channel_island() {
    let k = NativeGeos::new(0.01).unwrap();
    let reach_id = Id::from_name("iguazu");
    let profile = CourseProfile::from_points(reach_id, vec![[0., 0.], [2_000., 0.]]).unwrap();

    // Wide channel y in [-300, 300] with an island in the center around x = 1000, y in [-80, 80].
    let channel = rectangle(Bounds(0., -300., 2_000., 300.));
    let island = rectangle(Bounds(850., -80., 1_150., 80.));
    let split_channel = k
        .overlay(&channel, &island, Overlay::Difference)
        .unwrap()
        .unwrap();

    let arms = articulate_course_crest(&k, &split_channel, &profile, 1_000., 400.).unwrap();
    assert_eq!(
        arms.len(),
        2,
        "island inside channel must divide waterfall crest into two arms: {arms:?}"
    );
}

#[test]
fn delineate_field_uses_hysteresis_and_preserves_dry_island() {
    let k = NativeGeos::new(0.01).unwrap();
    let area = rectangle(Bounds(0., 0., 20_000., 20_000.));
    // Main marsh centered at (8 km, 10 km) with a dry island right at its center, plus an isolated
    // sub-threshold damp puddle at (17 km, 10 km) that peaks at 0.55 (< 0.7 core threshold).
    let wetness = |p: Point| -> Result<f64, String> {
        let d_marsh = (p[0] - 8_000.).hypot(p[1] - 10_000.);
        let d_island = (p[0] - 8_000.).hypot(p[1] - 10_000.);
        let marsh = if d_island < 1_300. {
            0.15
        } else {
            (1. - d_marsh / 5_500.).clamp(0., 1.)
        };
        let d_puddle = (p[0] - 17_000.).hypot(p[1] - 10_000.);
        let puddle = 0.55 * (1. - d_puddle / 2_500.).clamp(0., 1.);
        Ok(marsh.max(puddle))
    };

    let edge = Edge::still(7, "marsh-test", 400.);
    let regions = delineate_field(
        &k,
        &area,
        &wetness,
        DelineationSpec {
            threshold: 0.65,
            hysteresis_low: Some(0.35),
            min_area_km2: 0.5,
            mesh_m: 400.,
        },
        &edge,
    )
    .unwrap();

    assert_eq!(
        regions.len(),
        1,
        "hysteresis must keep main marsh and reject isolated sub-threshold puddle"
    );
    // Dry island center must remain outside the delineated marsh polygon.
    let island_pt = Geometry::Point {
        coordinates: Position::XY([8_000., 10_000.]),
    };
    let marsh_mask = k.prepare_area(&regions[0].geometry).unwrap();
    assert!(
        !marsh_mask.covers(&island_pt).unwrap(),
        "dry interior island must not be flooded by marsh delineation"
    );
}

#[test]
fn localize_along_network_favors_fault_intersections() {
    let lines = vec![
        vec![[0., 10_000.], [20_000., 10_000.]],
        vec![[10_000., 0.], [10_000., 20_000.]],
    ];
    let spec = NetworkLocalizeSpec {
        step_m: 500.,
        spacing: Spacing::new(9_000., 0.1),
        junction_radius_m: 1_000.,
        junction_boost: 2.2,
        threshold: 0.6,
        candidate_size_m: 2_000.,
    };
    let hits = localize_along_network(
        &lines,
        &|_| Ok(0.5), // Below 0.6 on bare segments, above 0.6 at the junction!
        spec,
        Chance::for_seed(11, "fault-vents"),
    )
    .unwrap();

    assert_eq!(hits.len(), 1);
    assert!(hits[0].at_junction);
    assert!((hits[0].position[0] - 10_000.).hypot(hits[0].position[1] - 10_000.) <= 1_000.);
}

#[test]
fn decompose_complex_preserves_membership_across_partial_crop() {
    let complex_id = Id::from_name("great-cataract-complex");
    let drops = vec![
        ("west-1", [1_000., 5_000.]),
        ("west-2", [2_500., 5_000.]),
        ("east-1", [8_000., 5_000.]),
        ("east-2", [9_200., 5_000.]),
    ];
    // Child frame captures only the eastern side arm (x in [6 km, 12 km]).
    let east_crop = Bounds(6_000., 0., 12_000., 10_000.);
    let members = decompose_complex(complex_id, east_crop, drops, |&(_, pt)| pt, 500.);

    assert_eq!(members.len(), 2);
    for m in &members {
        assert_eq!(m.whole_id, complex_id);
        assert_eq!(m.relation, Relation::PartOf { whole: complex_id });
    }
    assert_ne!(members[0].id, members[1].id);
}

#[test]
fn manifest_from_links_off_map_influence_with_explicit_provenance() {
    let k = NativeGeos::new(0.01).unwrap();
    let volcano_id = Id::from_name("off-map-caldera");
    let heat = Influence::new(
        volcano_id,
        Geometry::Point {
            coordinates: Position::XY([-4_000., 5_000.]),
        },
        12_000.,
        0.9,
    );
    let spring_anchor = Id::from_name("valley-spring");
    let out = manifest_from(
        &k,
        &[heat],
        &[(spring_anchor, [3_000., 5_000.]), (Id::from_name("far"), [20_000., 5_000.])],
        |_id, pt, active| {
            let (_inf, dist) = active[0];
            Ok(Some((
                pt,
                format!("Geothermal spring sustained by off-map caldera ({dist:.0} m away)"),
            )))
        },
    )
    .unwrap();

    assert_eq!(out.len(), 1);
    assert_eq!(out[0].causes, vec![volcano_id]);
    let map_rels = out[0]
        .relation
        .to_map_relations(&|_| "Mount Caldera".into());
    assert_eq!(map_rels.len(), 1);
    assert_eq!(map_rels[0].kind, "manifestationOf");
    assert_eq!(map_rels[0].target_id, volcano_id);
}

#[test]
fn generalize_and_articulate_body_produce_asymmetric_terrain_fitted_forms() {
    let k = NativeGeos::new(0.01).unwrap();
    let area = rectangle(Bounds(0., 0., 20_000., 20_000.));
    // East-west ridge at y = 10 km: gentle elevation change along X, steep cliff along Y.
    let ridge_h = |p: Point| -> Result<f64, String> {
        let dy = (p[1] - 10_000.).abs();
        let dx = (p[0] - 10_000.).abs();
        Ok(1_200. - dy * 0.25 - dx * 0.02)
    };
    let body = articulate_body_contour(
        &k,
        &area,
        Locus::exact([10_000., 10_000.]),
        &ridge_h,
        BodyArticulationSpec {
            characteristic_m: 2_500.,
            relief_scale_m: 120.,
            mesh_m: 250.,
            seed: 99,
            purpose: "volcanic-ridge-edifice",
        },
    )
    .unwrap()
    .expect("body articulated");
    let b = body.capture_bounds(&k).unwrap();
    let width_x = b.2 - b.0;
    let height_y = b.3 - b.1;
    assert!(
        width_x > height_y * 1.4,
        "articulated body must elongate along the ridge contour (x={width_x:.0}, y={height_y:.0})"
    );

    let env = generalize_envelope(&k, &[body]).unwrap().unwrap();
    assert!(k.area(&env.geometry).unwrap() > 1e6);

    let locus = generalize_locus(&[([0., 0.], 1.), ([4_000., 0.], 1.)]).unwrap();
    assert!((locus.position[0] - 2_000.).abs() < 1e-6);
    assert!((locus.uncertainty_m.unwrap() - 2_000.).abs() < 1e-6);
}
