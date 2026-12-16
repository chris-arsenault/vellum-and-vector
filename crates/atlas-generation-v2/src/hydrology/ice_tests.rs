use super::*;
use crate::past::WorldPast;
use atlas_spatial::geometry::NativeGeos;

const SPACING: f64 = 10_000.;

/// A 400 × 300 km world sampled every 10 km, whose climate and ground come from `site`.
fn domain<'a>(k: &'a NativeGeos, site: impl Fn(Point) -> Site + 'a) -> Domain<'a> {
    let bounds = Bounds(0., 0., 400_000., 300_000.);
    Domain {
        kernel: k,
        bounds,
        outline: rectangle(bounds),
        spacing: SPACING,
        adaptive: 1,
        scale: crate::scale::ScaleContext::from_lengths(bounds, SPACING, 1, false, false),
        lineage: Lineage::of_world(7),
        detail: Detail::World,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        presences: Default::default(),
        sample: Box::new(move |p| Ok(site(p))),
    }
}
fn land(height: f64, temperature_c: f64) -> Site {
    Site {
        height,
        coast: 1e6,
        inland_sea: false,
        permeability: 0.5,
        hardness: 0.5,
        crater: false,
        climate: HydroClimate {
            temperature_c,
            seasonal_range_c: 10.,
            rainfall_mm_year: 1500.,
            ..Default::default()
        },
        ..Site::default()
    }
}
const CENTRE: Point = [200_000., 150_000.];
/// A cold dome: −15 °C at the centre, warming 1 °C every 4 km outward.
fn dome(p: Point) -> Site {
    let r = (p[0] - CENTRE[0]).hypot(p[1] - CENTRE[1]);
    land(800., -15. + r / 4_000.)
}
fn rings(g: &Geometry) -> Vec<Vec<Point>> {
    crate::spatial::trace_paths(&match g {
        Geometry::Polygon { coordinates } => Geometry::MultiLineString {
            coordinates: coordinates.clone(),
        },
        Geometry::MultiPolygon { coordinates } => Geometry::MultiLineString {
            coordinates: coordinates.iter().flatten().cloned().collect(),
        },
        other => other.clone(),
    })
    .into_iter()
    .map(|ring| ring.into_iter().map(xy).collect())
    .collect()
}

/// The ice edge follows the climate between stations instead of their square cells.
#[test]
fn ice_outlines_follow_the_ice_edge_not_the_station_grid() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, dome);
    let c = IceControls::default();
    let ice = IceGeography::generate(&d, 3, &c, &WorldPast::typical(), None).unwrap();
    let cap = ice
        .records
        .iter()
        .find(|f| f.kind == "ice-cap")
        .expect("the cold dome holds an ice cap");
    // The true edge: where the present regime's ice margin crosses zero, by bisection.
    let regime = Regime::present(&c, &WorldPast::typical());
    let inside = |r: f64| regime.margin(&dome([CENTRE[0] + r, CENTRE[1]]), ICE) > 0.;
    let (mut lo, mut hi) = (0., 150_000.);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if inside(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let edge = lo;
    let worst = rings(&cap.geometry)
        .iter()
        .flatten()
        .map(|p| ((p[0] - CENTRE[0]).hypot(p[1] - CENTRE[1]) - edge).abs())
        .fold(0., f64::max);
    assert!(
        worst < 0.25 * SPACING,
        "outline strays {worst:.0} m from the {edge:.0} m ice edge"
    );
}

/// A cold peak: 3 km high at the centre, falling 20 m and warming 1 °C every 4 km out.
fn peak(p: Point) -> Site {
    let r = (p[0] - CENTRE[0]).hypot(p[1] - CENTRE[1]);
    land(3_000. - r * 0.02, -15. + r / 4_000.)
}

/// A cold mountain valley: its sides fall toward a trunk along the middle, which falls
/// east, warming from −12 °C at its head to beyond the ice's reach, and flattens onto a
/// plain past 350 km.
fn mountain_valley(p: Point) -> Site {
    let side = (p[1] - 150_000.).abs();
    let fall = p[0].min(350_000.) * 0.004 + (p[0] - 350_000.).max(0.) * 0.0005;
    land(2_500. - fall + side * 0.008, -12. + p[0] / 9_000.)
}

/// Ice wears its valley deepest where the most ice flows, sculpts the ground into troughs
/// between sharpened ridges, and lays what it wore as till and moraine at its margin and
/// outwash beyond: nothing is lost but what leaves the map.
#[test]
fn mountain_ice_wears_its_valleys_and_lays_what_it_wore() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, mountain_valley);
    let ice = IceGeography::generate(&d, 3, &IceControls::default(), &WorldPast::typical(), None)
        .unwrap();
    let r = ice.reshaping.as_deref().expect("ice reshapes the ground");
    let g = r.grid;
    let station = |p: Point| {
        let col = ((p[0] - g.bounds.0) / (g.bounds.2 - g.bounds.0) * g.cols as f64) as usize;
        let row = ((p[1] - g.bounds.1) / (g.bounds.3 - g.bounds.1) * g.rows as f64) as usize;
        row * g.cols + col
    };
    // The trunk, where the ice gathers, is worn deeper than the valley side.
    let trunk = f64::from(r.moved[station([150_000., 150_000.])]);
    let side = f64::from(r.moved[station([150_000., 60_000.])]);
    assert!(
        trunk < side - 50.,
        "trunk moved {trunk:.0} m, side {side:.0} m"
    );
    assert!(r.texture.contains(&Texture::Dissection));
    assert!(r.deposit.contains(&Some(Deposit::Till)));
    assert!(r.deposit.contains(&Some(Deposit::Outwash)));
}

/// Relict ice on a lowland scours knobs and basins under its thick core, presses the
/// land down there, lays till under itself and a moraine at its margin.
#[test]
fn relict_ice_scours_presses_and_lays_till_on_a_lowland() {
    let k = NativeGeos::new(0.01).unwrap();
    // A low plain cooling north: the north lies deep inside relict glaciation's reach.
    let d = domain(&k, |p| land(150. + p[0] * 0.0002, 26. - p[1] / 12_000.));
    let ice = IceGeography::generate(&d, 3, &IceControls::default(), &WorldPast::typical(), None)
        .unwrap();
    let r = ice
        .reshaping
        .as_deref()
        .expect("relict ice reshapes the ground");
    let g = r.grid;
    let row = |y: f64| ((y - g.bounds.1) / (g.bounds.3 - g.bounds.1) * g.rows as f64) as usize;
    let mean_moved = |y: f64| {
        let i = row(y) * g.cols;
        (i..i + g.cols).map(|k| f64::from(r.moved[k])).sum::<f64>() / g.cols as f64
    };
    assert!(r.texture.contains(&Texture::Scour));
    let kinds: Vec<&str> = ice.records.iter().map(|f| f.kind.as_str()).collect();
    assert!(
        kinds.contains(&"scoured-lowland") && kinds.contains(&"till-plain"),
        "{kinds:?}"
    );
    assert!(r.deposit.contains(&Some(Deposit::Till)));
    // The core, under the thickest ice, stands lower than the ground near the margin.
    assert!(
        mean_moved(280_000.) < mean_moved(120_000.) - 20.,
        "core moved {:.0} m, margin {:.0} m",
        mean_moved(280_000.),
        mean_moved(120_000.)
    );
}

/// Relict glaciation scars ground far warmer and drier than any that holds ice today.
#[test]
fn relict_glaciation_scars_warm_dry_ground() {
    let k = NativeGeos::new(0.01).unwrap();
    // A dry plateau sloping east from 2 km high, 8 °C at the top and warming downhill:
    // too warm and too dry for ice to form from snow.
    let d = domain(&k, |p| {
        let fall = p[0] / 400_000.;
        let wobble = ((p[1] / 37_000.).sin() * 0.5 + 0.5) * 60.;
        let mut s = land(2_000. * (1. - fall) + wobble, 8. + 6. * fall);
        s.climate.rainfall_mm_year = 150.;
        s
    });
    let ice = IceGeography::generate(&d, 3, &IceControls::default(), &WorldPast::typical(), None)
        .unwrap();
    let kinds: Vec<&str> = ice.records.iter().map(|f| f.kind.as_str()).collect();
    assert!(
        !kinds
            .iter()
            .any(|k| matches!(*k, "ice-cap" | "snowfield" | "glacier")),
        "{kinds:?}"
    );
    assert!(kinds.contains(&"relict-icefield"), "{kinds:?}");
    assert!(kinds.contains(&"glacial-trough"), "{kinds:?}");
}

/// Relict outlets from under today's ice cap scar the ground beyond its present edge.
#[test]
fn relict_outlets_scar_ground_beyond_todays_ice() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, peak);
    let c = IceControls::default();
    let ice = IceGeography::generate(&d, 3, &c, &WorldPast::typical(), None).unwrap();
    let glaciers: Vec<Id> = ice
        .records
        .iter()
        .filter(|f| f.kind == "glacier")
        .map(|f| f.id)
        .collect();
    let present = Regime::present(&c, &WorldPast::typical());
    let beyond = ice
        .records
        .iter()
        .filter(|f| f.kind == "moraine" && !glaciers.contains(&f.cause))
        .filter(|f| {
            rings(&f.geometry)
                .iter()
                .flatten()
                .all(|p| present.margin(&peak(*p), ICE) < 0.)
        })
        .count();
    assert!(beyond > 0, "no relict moraine lies beyond today's ice");
}

/// Ice flowing off coastal mountains wears its troughs below the sea where they reach
/// the coast: the sea floods in as fjords.
#[test]
fn coastal_ice_wears_fjords_the_sea_floods() {
    let k = NativeGeos::new(0.01).unwrap();
    // Cold mountains rising steeply north from a southern sea, ribbed into valleys.
    let d = domain(&k, |p| {
        let shore = 20_000.;
        let mut s = land(
            100. + (p[1] - shore) * 0.012 - (p[0] / 40_000.).sin().abs() * 300.,
            -14. + (300_000. - p[1]) / 60_000.,
        );
        s.coast = p[1] - shore;
        if s.coast < 0. {
            s.height = -200.;
        }
        s
    });
    let ice = IceGeography::generate(&d, 3, &IceControls::default(), &WorldPast::typical(), None)
        .unwrap();
    let kinds: Vec<&str> = ice.records.iter().map(|f| f.kind.as_str()).collect();
    assert!(kinds.contains(&"drowned-ground"), "{kinds:?}");
}

#[test]
fn regional_ice_preserves_parent_reshaping_and_classifies_by_physical_area() {
    let k = NativeGeos::new(0.01).unwrap();
    let mut parent_reshaping =
        Reshaping::empty(Bounds(0., 0., 100_000., 100_000.), 10, 10, None, 5);
    for i in 0..parent_reshaping.moved.len() {
        parent_reshaping.moved[i] = -90.0;
        parent_reshaping.laid[i] = 18.0;
        parent_reshaping.deposit[i] = Some(Deposit::Till);
    }
    let parent = IceGeography {
        reshaping: Some(std::sync::Arc::new(parent_reshaping)),
        ..IceGeography::default()
    };
    // Small 40 x 40 km mountain province with a cold summit (< 2,500 km²): must classify as
    // a snowfield rather than a continental ice-cap, while preserving parent glacial carving & till.
    let bounds = Bounds(30_000., 30_000., 70_000., 70_000.);
    let d = Domain {
        kernel: &k,
        bounds,
        outline: rectangle(bounds),
        spacing: 2_500.,
        adaptive: 1,
        scale: crate::scale::ScaleContext::from_lengths(bounds, 2_500., 1, false, true),
        lineage: Lineage::of_world(7),
        detail: Detail::Region,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        presences: Default::default(),
        sample: Box::new(|p| {
            let r = (p[0] - 50_000.).hypot(p[1] - 50_000.);
            let h = 2_800. * (-(r / 12_000.).powi(2)).exp();
            let temp = -12. + r / 1_200.;
            let mut s = land(h, temp);
            s.climate.rainfall_mm_year = 1_600.;
            Ok(s)
        }),
    };
    let ice = IceGeography::generate(
        &d,
        3,
        &IceControls::default(),
        &WorldPast::typical(),
        Some(&parent),
    )
    .unwrap();
    assert!(
        ice.records.iter().any(|f| f.kind == "snowfield")
            && !ice.records.iter().any(|f| f.kind == "ice-cap"),
        "sub-2,500 km² regional snow patch must classify as snowfield, not ice-cap: {:?}",
        ice.records
            .iter()
            .map(|f| f.kind.as_str())
            .collect::<Vec<_>>()
    );
    let r = ice.reshaping.as_ref().expect("regional ice reshaping");
    assert!(
        r.moved_at([35_000., 35_000.]) <= -85.0,
        "regional ice must preserve parent glacial carving (got {:.1} m)",
        r.moved_at([35_000., 35_000.])
    );
    assert_eq!(
        r.deposit_at([35_000., 35_000.]).map(|(dep, _)| dep),
        Some(Deposit::Till)
    );
}
