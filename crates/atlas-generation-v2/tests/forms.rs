//! The place forms on constructed lines, points, areas and fields: each builds the shape
//! its cause gives a place, within the margin its edge noise allows.
use atlas_generation_v2::forming::{
    around, corridor, halo, level, plume, reach, shore, Carry, Contour, Edge, Network, Way,
};
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Geometry, Position};
use atlas_spatial::geometry::NativeGeos;

const KM: f64 = 1_000.;

fn edge() -> Edge<'static> {
    Edge {
        seed: 7,
        purpose: "test forms",
        pull_m: 4. * KM,
        scale_m: 60. * KM,
        mesh_m: 5. * KM,
        detail: None,
    }
}
fn line(points: &[[f64; 2]]) -> Geometry {
    Geometry::LineString {
        coordinates: points
            .iter()
            .map(|&[x, y]| Position::XY([x * KM, y * KM]))
            .collect(),
    }
}
fn covers(k: &NativeGeos, g: &Geometry, x: f64, y: f64) -> bool {
    k.covers_points(g, &[Position::XY([x * KM, y * KM])])
        .unwrap()[0]
}
fn km2(k: &NativeGeos, g: &Geometry) -> f64 {
    k.area(g).unwrap() / 1e6
}
fn within(k: &NativeGeos, g: &Geometry, b: Bounds) -> f64 {
    k.overlay(g, &rectangle(b), atlas_map::spatial::Overlay::Intersection)
        .unwrap()
        .map_or(0., |x| km2(k, &x))
}

/// A corridor is as wide about its line as asked, give or take its noise: 20 km either
/// side of a 500 km line holds about 500 × 40 km and the line's ends; ground 10 km off
/// it lies in it, ground 30 km off does not. Asked to widen along the line, it does.
#[test]
fn a_corridor_is_as_wide_as_asked_about_its_line() {
    let k = NativeGeos::new(0.02).unwrap();
    let river = line(&[[0., 500.], [500., 500.]]);
    let even = corridor(&k, &river, &|_, _| 20. * KM, &edge())
        .unwrap()
        .unwrap();
    let expected = 500. * 40. + std::f64::consts::PI * 400.;
    assert!(
        (km2(&k, &even) - expected).abs() <= 0.15 * expected,
        "{:.0} km² for {expected:.0}",
        km2(&k, &even)
    );
    for x in [50., 250., 450.] {
        assert!(covers(&k, &even, x, 510.) && covers(&k, &even, x, 490.));
        assert!(!covers(&k, &even, x, 530.) && !covers(&k, &even, x, 470.));
    }
    let widening = corridor(&k, &river, &|_, along| 5. * KM + along / 20., &edge())
        .unwrap()
        .unwrap();
    let (near, far) = (
        within(&k, &widening, Bounds(0., 0., 250. * KM, 1e6 * KM)),
        within(&k, &widening, Bounds(250. * KM, 0., 500. * KM, 1e6 * KM)),
    );
    assert!(
        far > 1.5 * near,
        "{near:.0} km² near its start, {far:.0} far along"
    );
}

/// A shore is the band inside an area's edge, none of it outside; `around` keeps the
/// area and adds the band beyond its edge.
#[test]
fn a_shore_lies_inside_its_edge_and_around_holds_the_area_and_its_rim() {
    let k = NativeGeos::new(0.02).unwrap();
    let island = rectangle(Bounds(100. * KM, 100. * KM, 500. * KM, 500. * KM));
    let band = shore(&k, &island, &|_, _| 30. * KM, true, &edge())
        .unwrap()
        .unwrap();
    let outside = k
        .overlay(&band, &island, atlas_map::spatial::Overlay::Difference)
        .unwrap()
        .map_or(0., |g| km2(&k, &g));
    assert!(outside < 1., "{outside:.1} km² of shore outside the land");
    let expected = 4. * 400. * 30. - 4. * 30. * 30.;
    assert!((km2(&k, &band) - expected).abs() <= 0.15 * expected);
    assert!(covers(&k, &band, 115., 300.) && !covers(&k, &band, 300., 300.));
    let with = around(&k, &island, &|_, _| 30. * KM, &edge())
        .unwrap()
        .unwrap();
    assert!(covers(&k, &with, 300., 300.) && covers(&k, &with, 515., 300.));
    assert!(!covers(&k, &with, 545., 300.));
}

/// A halo reaches as far each way as asked: twice as far east as elsewhere, it stands
/// about twice as far east of its point as west.
#[test]
fn a_halo_reaches_as_far_each_way_as_asked() {
    let k = NativeGeos::new(0.02).unwrap();
    let at = [500. * KM, 500. * KM];
    let east = |d: [f64; 2]| if d[0] > 0.5 { 100. * KM } else { 50. * KM };
    let g = halo(&k, at, &east, &edge()).unwrap().unwrap();
    let Bounds(w, _, e, _) = k.bounds(&g).unwrap();
    let ratio = (e - at[0]) / (at[0] - w);
    assert!((1.7..=2.3).contains(&ratio), "east {ratio:.2} times west");
}

/// The level form keeps the ground where a field stands above its level: a field rising
/// north, above 600 km, is the land's northern 400 km, edged within a mesh step and the
/// edge's pull of the line.
#[test]
fn a_level_keeps_the_ground_beyond_its_contour() {
    let k = NativeGeos::new(0.02).unwrap();
    let land = rectangle(Bounds(0., 0., 1000. * KM, 1000. * KM));
    let north = |p: [f64; 2]| Ok(p[1]);
    let contour = Contour {
        level: 600. * KM,
        above: true,
        mesh_m: 10. * KM,
    };
    let g = level(&k, &land, &north, contour, &edge()).unwrap().unwrap();
    assert!((km2(&k, &g) - 400_000.).abs() <= 0.05 * 400_000.);
    let Bounds(_, s, _, _) = k.bounds(&g).unwrap();
    assert!(
        (s / KM - 600.).abs() <= 10. + 4.,
        "its edge at {:.0} km",
        s / KM
    );
    let below = Contour {
        above: false,
        ..contour
    };
    let g = level(&k, &land, &north, below, &edge()).unwrap().unwrap();
    assert!((km2(&k, &g) - 600_000.).abs() <= 0.05 * 600_000.);
}

/// A reach runs as far along a network as asked: downstream it follows each line into
/// the next; upstream it goes back up every branch that leads in.
#[test]
fn a_reach_runs_down_and_up_its_network() {
    let km = |p: &[[f64; 2]]| p.iter().map(|&[x, y]| [x * KM, y * KM]).collect::<Vec<_>>();
    let lines = vec![
        km(&[[0., 0.], [100., 0.]]),
        km(&[[100., 0.], [200., 0.]]),
        km(&[[200., 0.], [300., 0.]]),
        // A branch joining where the third line starts, as a tributary joins a river.
        km(&[[200., 80.], [200., 0.]]),
    ];
    let next = vec![Some(1), Some(2), None, Some(2)];
    let net = Network {
        lines: &lines,
        next: &next,
    };
    let down = reach(&net, [50. * KM, 0.], 120. * KM, Way::Down, 5. * KM);
    let end = *down[0].last().unwrap();
    assert!((end[0] / KM - 170.).abs() < 1. && end[1].abs() < 1.);
    // Up from 250 km by 100 km: back to 150 km on the main line, and 50 km up the branch
    // that joins at 200 km.
    let up = reach(&net, [250. * KM, 0.], 100. * KM, Way::Up, 5. * KM);
    let highest = up.iter().flatten().map(|p| p[1]).fold(0., f64::max);
    assert!(
        (highest / KM - 50.).abs() < 1.,
        "up the branch {:.0} km",
        highest / KM
    );
    let westmost = up
        .iter()
        .flatten()
        .map(|p| p[0])
        .fold(f64::INFINITY, f64::min);
    assert!(
        (westmost / KM - 150.).abs() < 1.,
        "up to {:.0} km",
        westmost / KM
    );
    // Up from 230 km by 20 km: it never reaches the branch's mouth.
    let up = reach(&net, [230. * KM, 0.], 20. * KM, Way::Up, 5. * KM);
    assert!(
        up.iter().flatten().all(|p| p[1].abs() < 1.),
        "a short reach climbed the branch"
    );
    assert!(reach(&net, [50. * KM, 50. * KM], 10. * KM, Way::Down, 5. * KM).is_empty());
}

/// A plume runs along its field as far as it is carried and widens as it goes; where the
/// field turns, the plume turns with it.
#[test]
fn a_plume_runs_with_its_field_widening_and_turning() {
    let k = NativeGeos::new(0.02).unwrap();
    let carry = Carry {
        reach_m: 300. * KM,
        step_m: 5. * KM,
        width_m: 5. * KM,
        spread: 0.2,
    };
    let east = |_: [f64; 2]| Ok(Some([1., 0.]));
    let g = plume(&k, &[[100. * KM, 500. * KM]], &east, carry, &edge())
        .unwrap()
        .unwrap();
    let Bounds(_, _, e, _) = k.bounds(&g).unwrap();
    assert!((e / KM - 400.).abs() < 80., "it runs to {:.0} km", e / KM);
    let span = |x: f64| {
        (0..200)
            .map(|j| 400. + j as f64)
            .filter(|&y| covers(&k, &g, x, y))
            .count()
    };
    assert!(
        span(350.) > 2 * span(150.),
        "{} km wide near, {} far",
        span(150.),
        span(350.)
    );
    // Turning north as it goes: its far end stands north of where it set out.
    let turning = |p: [f64; 2]| {
        let a = ((p[0] / KM - 100.) / 300.).clamp(0., 1.) * 0.8;
        Ok(Some([a.cos(), a.sin()]))
    };
    let g = plume(&k, &[[100. * KM, 500. * KM]], &turning, carry, &edge())
        .unwrap()
        .unwrap();
    let Bounds(_, _, _, n) = k.bounds(&g).unwrap();
    assert!(
        n / KM > 600.,
        "a turning plume reaches {:.0} km north",
        n / KM
    );
}

#[test]
fn adaptive_edge_and_level_resolve_sub_cell_contours_and_corridors() {
    use atlas_generation_v2::detail::{DetailMap, DetailTrigger};
    use atlas_generation_v2::scale::WorldFrame;
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 200. * KM, 200. * KM);
    let world = WorldFrame {
        bounds: frame,
        geography: None,
    };
    let area = rectangle(frame);
    let base_m = 20. * KM;
    let gorge_line = vec![[100. * KM, 20. * KM], [100. * KM, 180. * KM]];
    let triggers = vec![DetailTrigger::Path {
        points: gorge_line,
        extra_half_width_m: 8. * KM,
        max_octaves: 3,
    }];
    let dm1 = DetailMap::build(world, frame, base_m, 1, triggers.clone());
    let dm8 = DetailMap::build(world, frame, base_m, 8, triggers);

    // Narrow 3 km half-width canyon below a 20 km coarse mesh: 1x misses or aliases it,
    // while 8x adaptive level resolves the 6 km x 140 km (~840 km2) trough cleanly.
    let canyon = |p: [f64; 2]| -> Result<f64, String> {
        let in_y = (30. * KM..=170. * KM).contains(&p[1]);
        let dx = (p[0] - 100. * KM).abs();
        Ok(if in_y && dx < 3. * KM { -40. } else { 50. })
    };
    let contour = Contour {
        level: 0.,
        above: false,
        mesh_m: base_m,
    };
    let c1 = level(
        &k,
        &area,
        &canyon,
        contour,
        &Edge::still_detail(9, "canyon", &dm1),
    )
    .unwrap();
    let c8 = level(
        &k,
        &area,
        &canyon,
        contour,
        &Edge::still_detail(9, "canyon", &dm8),
    )
    .unwrap()
    .expect("8x level resolves sub-cell canyon");
    let a1 = c1.as_ref().map_or(0., |g| km2(&k, g));
    let a8 = km2(&k, &c8);
    assert!(
        (a8 - 840.).abs() < 260. && (a1 - 840.).abs() > (a8 - 840.).abs() + 180.,
        "8x contour area {a8:.0} km2 must track 840 km2 canyon far closer than 1x ({a1:.0} km2)"
    );

    // Narrow 2 km half-width riparian corridor (< 0.25 * 20 km = 5 km 1x cutoff, >= 0.25 * 2.5 km 8x cutoff).
    let stream = line(&[[100., 30.], [100., 170.]]);
    let r1 = corridor(
        &k,
        &stream,
        &|_, _| 3. * KM,
        &Edge::of_detail(9, "riparian", &dm1),
    )
    .unwrap();
    let r8 = corridor(
        &k,
        &stream,
        &|_, _| 3. * KM,
        &Edge::of_detail(9, "riparian", &dm8),
    )
    .unwrap();
    assert!(
        r1.is_none(),
        "1x drops sub-cutoff 3 km corridor on 20 km base mesh"
    );
    assert!(
        r8.is_some_and(|g| km2(&k, &g) > 200.),
        "8x adaptive Edge resolves narrow corridor inside DetailMap trigger band"
    );
}
