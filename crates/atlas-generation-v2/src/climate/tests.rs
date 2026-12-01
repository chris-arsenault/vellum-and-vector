use super::*;
use atlas_gis::geometry::NativeGeos;
use atlas_map::{
    regions::rectangle,
    spatial::{Overlay, Predicate, SpatialKernel},
    Bounds, Geometry, Id,
};

const FRAME: Bounds = Bounds(0., 0., 1_200_000., 600_000.);
const STEP: f64 = 15_000.;
const RIDGE: f64 = 550_000.;
fn coast() -> Geometry {
    rectangle(Bounds(0., 0., 200_000., 600_000.))
}
fn relief(p: Point) -> [f64; 2] {
    let shore = p[0] - 200_000.;
    let h = if shore <= 0. {
        -300.
    } else {
        100. + 2450. * (-((p[0] - RIDGE) / 82_000.).powi(2)).exp()
    };
    [h, shore]
}
fn domain() -> ClimateDomain {
    ClimateDomain::fixture(FRAME, STEP, Some(coast()), relief)
}
fn quiet(_: Point) -> ClimateForcing {
    ClimateForcing::default()
}
fn run(
    d: &ClimateDomain,
    c: &ClimateControls,
    forcing: &dyn Fn(Point) -> ClimateForcing,
) -> Climate {
    let k = NativeGeos::new(0.01).unwrap();
    let sources = ClimateSources::sample(d, &|p, _| Ok(forcing(p))).unwrap();
    let thermal = temperature(d, 2, &c.temperature, None, &sources).unwrap();
    let ocean = ocean_circulation(&k, d, &thermal, 3, &c.currents, None, &sources).unwrap();
    let wind = wind(d, &thermal, &ocean, 4, &c.wind, None, &sources).unwrap();
    let moisture = moisture(d, &thermal, &ocean, &wind, 5, &c.moisture, None, &sources).unwrap();
    Climate {
        thermal,
        ocean,
        wind,
        moisture,
    }
}
#[test]
fn calibrated_heat_separates_highlands_belts_coasts_and_fire_support() {
    let d = domain();
    let mut controls = ThermalControls::default();
    let neutral = ClimateSources::sample(&d, &|p, _| Ok(quiet(p))).unwrap();
    let temp = temperature(&d, 14, &controls, None, &neutral).unwrap();
    let at = |x, y| temp.sample([x, y]).unwrap();
    assert!(at(RIDGE, 300_000.).mean_c + 11. < at(320_000., 300_000.).mean_c);
    assert!(at(310_000., 300_000.).mean_c > at(310_000., 580_000.).mean_c + 17.);
    assert!(
        at(1_050_000., 510_000.).seasonal_range_c > at(150_000., 510_000.).seasonal_range_c + 10.
    );
    controls.warmth_c = 5.;
    let sources = ClimateSources::sample(&d, &|p, _| {
        Ok(ClimateForcing {
            fire_warming_c: if p[0] > 800_000. { 7. } else { 0. },
            ..Default::default()
        })
    })
    .unwrap();
    let warmer = temperature(&d, 14, &controls, None, &sources).unwrap();
    assert!(
        warmer.sample([900_000., 300_000.]).unwrap().mean_c > at(900_000., 300_000.).mean_c + 11.
    );
    assert!(
        warmer.sample([300_000., 300_000.]).unwrap().winter_c()
            > at(300_000., 300_000.).winter_c() + 4.
    );
}
#[test]
fn gyres_turn_both_ways_and_pressure_corridors_respect_islands() {
    let k = NativeGeos::new(0.1).unwrap();
    let island = rectangle(Bounds(400_000., 120_000., 800_000., 480_000.));
    let sea = k
        .overlay(&rectangle(FRAME), &island, Overlay::Difference)
        .unwrap()
        .unwrap();
    let d = ClimateDomain::fixture(FRAME, STEP, Some(sea.clone()), |p| {
        if p[0] > 400_000. && p[0] < 800_000. && p[1] > 120_000. && p[1] < 480_000. {
            [100., 5000.]
        } else {
            [-650., -5000.]
        }
    });
    let source = Id::from_name("pressure ray");
    let forcing = |p: Point| ClimateForcing {
        pressure_source: Some(source),
        pressure_upwelling: if p[0] < 300_000. { 0.8 } else { 0. },
        pressure_storm: if p[0] < 300_000. { 0.65 } else { 0. },
        pressure_wake: if p[0] < 300_000. && p[1] > 290_000. && p[1] < 310_000. {
            0.85
        } else {
            0.
        },
        pressure_direction: [1., 0.],
        ..Default::default()
    };
    let c = run(&d, &ClimateControls::default(), &forcing);
    let response = c.ocean.sample([150_000., 300_000.]).unwrap();
    assert!(response.upwelling > 0.5 && response.warm_wake > 0.6);
    assert!(c.wind.sample([150_000., 300_000.]).unwrap().storm > 0.6);
    assert!(c.ocean.routes.iter().any(|r| r.deep));
    assert!(c
        .ocean
        .routes
        .iter()
        .any(|r| r.pressure_source == Some(source)));
    assert!(c.wind.storms.iter().any(|s| s.source == source));
    assert!(c
        .ocean
        .routes
        .iter()
        .filter(|r| !r.deep && r.pressure_source.is_none())
        .any(|r| r.points.windows(2).any(|p| p[1][0] < p[0][0])
            && r.points.windows(2).any(|p| p[1][0] > p[0][0])));
    for f in c.ocean.features() {
        assert!(k.relation(&sea, &f.geometry, Predicate::Covers).unwrap());
    }
    assert!(c
        .ocean
        .sample_in(&k, [500_000., 310_000.])
        .unwrap()
        .is_none());
}

#[test]
fn regional_climate_keeps_parent_crossings_and_shared_edge_samples() {
    let k = NativeGeos::new(0.01).unwrap();
    let world = run(&domain(), &ClimateControls::default(), &quiet);
    let crop = Bounds(120_000., 170_000., 600_000., 418_000.);
    let sea = k
        .overlay(&rectangle(crop), &coast(), Overlay::Intersection)
        .unwrap();
    let d = ClimateDomain::fixture(crop, 8300., sea, |p| {
        let [h, c] = relief(p);
        [if c > 0. { h + 1150. } else { h }, c]
    });
    let sources = ClimateSources::sample(&d, &|_, _| Ok(ClimateForcing::default())).unwrap();
    let t = temperature(&d, 21, &Default::default(), Some(&world.thermal), &sources).unwrap();
    let o = ocean_circulation(
        &k,
        &d,
        &t,
        22,
        &Default::default(),
        Some(&world.ocean),
        &sources,
    )
    .unwrap();
    let w = wind(
        &d,
        &t,
        &o,
        23,
        &Default::default(),
        Some(&world.wind),
        &sources,
    )
    .unwrap();
    let m = moisture(
        &d,
        &t,
        &o,
        &w,
        24,
        &Default::default(),
        Some(&world.moisture),
        &sources,
    )
    .unwrap();
    let edge = [crop.0, 280_452.3];
    assert!(
        (t.sample(edge).unwrap().mean_c - world.thermal.sample(edge).unwrap().mean_c).abs() < 0.01
    );
    assert!(
        (m.sample(edge).unwrap().annual_mm - world.moisture.sample(edge).unwrap().annual_mm).abs()
            < 0.2
    );
    assert!(
        (w.sample(edge).unwrap().vector[0] - world.wind.sample(edge).unwrap().vector[0]).abs()
            < 0.001
    );
    assert!(
        world.thermal.sample([350_000., 290_000.]).unwrap().mean_c
            > t.sample([350_000., 290_000.]).unwrap().mean_c + 3.
    );
    assert!(o
        .routes
        .iter()
        .any(|r| world.ocean.routes.iter().any(|s| s.id == r.id)));
}
#[test]
fn reversing_wind_moves_the_lee_and_changes_which_side_of_a_ridge_gets_rain() {
    let d = domain();
    let mut controls = ClimateControls::default();
    controls.wind.bearing_degrees = Some(0.);
    let east = run(&d, &controls, &quiet);
    controls.wind.bearing_degrees = Some(180.);
    let west = run(&d, &controls, &quiet);
    let [a, b] = [[RIDGE - 69_000., 300_000.], [RIDGE + 69_000., 300_000.]];
    assert!(east.wind.sample(b).unwrap().shelter > east.wind.sample(a).unwrap().shelter + 0.2);
    assert!(west.wind.sample(a).unwrap().shelter > west.wind.sample(b).unwrap().shelter + 0.2);
    let rain = |v: &Climate, p| v.moisture.sample(p).unwrap().annual_mm;
    assert!(rain(&east, a) > rain(&east, b) * 1.5);
    assert!(rain(&west, b) > rain(&west, a) * 1.2);
}

#[test]
fn a_narrow_open_strait_exchanges_water_between_return_loops() {
    let k = NativeGeos::new(0.1).unwrap();
    let left = rectangle(Bounds(20_000., 60_000., 490_000., 540_000.));
    let right = rectangle(Bounds(570_000., 60_000., 1_060_000., 540_000.));
    let strait = rectangle(Bounds(480_000., 285_000., 580_000., 315_000.));
    let sea = k.union_all(&[left, right, strait]).unwrap().unwrap();
    let d = ClimateDomain::fixture(FRAME, STEP, Some(sea.clone()), |_| [-300., -5000.]);
    let sources = ClimateSources::sample(&d, &|_, _| Ok(ClimateForcing::default())).unwrap();
    let thermal = temperature(&d, 1, &ThermalControls::default(), None, &sources).unwrap();
    let ocean = ocean_circulation(
        &k,
        &d,
        &thermal,
        5,
        &CurrentControls::default(),
        None,
        &sources,
    )
    .unwrap();
    let cross = rectangle(Bounds(520_000., 285_000., 540_000., 315_000.));
    let crossings: Vec<_> = ocean
        .features()
        .into_iter()
        .filter(|f| {
            k.relation(&cross, &f.geometry, Predicate::Intersects)
                .unwrap()
        })
        .collect();
    assert!(
        crossings.iter().any(|f| f.kind == "surface-current"),
        "A surface exchange must reach the strait"
    );
    assert!(
        crossings.iter().any(|f| f.kind == "deep-current"),
        "The strait must have a return"
    );
}
