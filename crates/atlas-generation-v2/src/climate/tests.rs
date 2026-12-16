use super::{
    testing::{self, Climate, ClimateControls},
    *,
};
use crate::{
    geography::{Owned, Upstream},
    spatial::smooth,
};
use atlas_map::{
    regions::rectangle,
    spatial::{Overlay, Predicate, SpatialKernel},
    Bounds, Geometry, Id,
};
use atlas_spatial::geometry::NativeGeos;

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
    d: ClimateDomain,
    c: &ClimateControls,
    forcing: &dyn Fn(Point) -> ClimateForcing,
) -> Climate {
    let k = NativeGeos::new(0.01).unwrap();
    let d = d.force(&|p, _| Ok(forcing(p))).unwrap();
    testing::run(&k, &d, c, None)
}
/// World temperature after the wind and currents it reads, at their default controls.
fn thermal(
    d: ClimateDomain,
    c: &ThermalControls,
    forcing: &dyn Fn(Point) -> ClimateForcing,
) -> Thermal {
    let controls = ClimateControls {
        temperature: c.clone(),
        ..Default::default()
    };
    run(d, &controls, forcing).thermal
}
#[test]
fn calibrated_heat_separates_highlands_belts_coasts_and_fire_support() {
    let mut controls = ThermalControls::default();
    let temp = thermal(domain(), &controls, &quiet);
    let at = |x, y| temp.sample([x, y]).unwrap();
    assert!(at(RIDGE, 300_000.).mean_c + 11. < at(320_000., 300_000.).mean_c);
    assert!(at(310_000., 300_000.).mean_c > at(310_000., 580_000.).mean_c + 17.);
    assert!(
        at(1_050_000., 510_000.).seasonal_range_c > at(150_000., 510_000.).seasonal_range_c + 10.
    );
    controls.warmth_c = 5.;
    let fire = |p: Point| ClimateForcing {
        fire_warming_c: if p[0] > 800_000. { 7. } else { 0. },
        ..Default::default()
    };
    let warmer = thermal(domain(), &controls, &fire);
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
    let c = run(d, &ClimateControls::default(), &forcing);
    let response = c.ocean.sample([150_000., 300_000.]).unwrap();
    assert!(response.upwelling > 0.5 && response.warm_wake > 0.6);
    assert!(c.ocean.storm([150_000., 300_000.]) > 0.6);
    assert!(c
        .ocean
        .routes
        .iter()
        .any(|r| r.pressure_source == Some(source)));
    assert!(c.ocean.storms.iter().any(|s| s.source == source));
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
    let world = run(domain(), &ClimateControls::default(), &quiet);
    let crop = Bounds(120_000., 170_000., 600_000., 418_000.);
    let sea = k
        .overlay(&rectangle(crop), &coast(), Overlay::Intersection)
        .unwrap();
    let d = ClimateDomain::fixture(crop, 8300., sea, |p| {
        let [h, c] = relief(p);
        [if c > 0. { h + 1150. } else { h }, c]
    });
    let region = testing::run(&k, &d, &ClimateControls::default(), Some(&world));
    let (t, m, w, o) = (
        &region.thermal,
        &region.moisture,
        &region.wind,
        &region.ocean,
    );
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
/// A refined map reads hills its parent could not, and its broad country stays as wet as the
/// parent made it: the hills move rain about within that country.
#[test]
fn a_refined_map_is_as_wet_as_its_parent_and_varies_over_its_own_hills() {
    let k = NativeGeos::new(0.01).unwrap();
    let world = run(domain(), &ClimateControls::default(), &quiet);
    let crop = Bounds(220_000., 180_000., 580_000., 420_000.);
    let hills = |p: Point| {
        let [h, c] = relief(p);
        let hill = (p[0] / 4_000.).sin() * (p[1] / 4_600.).sin();
        [h + 320. * (1. + hill), c]
    };
    let d = ClimateDomain::fixture(crop, 3_000., None, hills);
    let region = testing::run(&k, &d, &ClimateControls::default(), Some(&world));
    let rain = |c: &Climate, p: Point| c.moisture.sample(p).unwrap().annual_mm;
    let mut varied = 0.;
    for (x, y) in (0..3).flat_map(|x| (0..2).map(move |y| (x, y))) {
        let at = |i: usize, j: usize| {
            [
                260_000. + 100_000. * x as f64 + 4_000. * i as f64,
                210_000. + 100_000. * y as f64 + 4_000. * j as f64,
            ]
        };
        let points: Vec<Point> = (0..20)
            .flat_map(|i| (0..20).map(move |j| (i, j)))
            .map(|(i, j)| at(i, j))
            .collect();
        let mean = |c: &Climate| points.iter().map(|&p| rain(c, p)).sum::<f64>() / 400.;
        let (parent, child) = (mean(&world), mean(&region));
        assert!(
            (child / parent - 1.).abs() < 0.15,
            "country {x},{y} had {parent:.0} mm on the parent and {child:.0} mm refined"
        );
        varied += points
            .iter()
            .map(|&p| (rain(&region, p) / rain(&world, p) - child / parent).abs())
            .sum::<f64>()
            / 2_400.;
    }
    assert!(
        varied > 0.04,
        "the refined map's hills vary its rain by {varied:.3}"
    );
}
#[test]
fn reversing_wind_moves_the_lee_and_changes_which_side_of_a_ridge_gets_rain() {
    let mut controls = ClimateControls::default();
    controls.wind.bearing_degrees = Some(0.);
    let east = run(domain(), &controls, &quiet);
    controls.wind.bearing_degrees = Some(180.);
    let west = run(domain(), &controls, &quiet);
    let [a, b] = [[RIDGE - 69_000., 300_000.], [RIDGE + 69_000., 300_000.]];
    assert!(east.wind.sample(b).unwrap().shelter > east.wind.sample(a).unwrap().shelter + 0.2);
    assert!(west.wind.sample(a).unwrap().shelter > west.wind.sample(b).unwrap().shelter + 0.2);
    let rain = |v: &Climate, p| v.moisture.sample(p).unwrap().annual_mm;
    assert!(rain(&east, a) > rain(&east, b) * 1.5);
    assert!(rain(&west, b) > rain(&west, a) * 1.2);
}

#[test]
fn temperature_follows_the_wind_and_the_warm_wake_of_currents() {
    let mut controls = ClimateControls::default();
    // Sea air reaches farther inland when the wind blows onshore from the western sea.
    let inland = [400_000., 520_000.];
    controls.wind.bearing_degrees = Some(0.);
    let onshore = run(domain(), &controls, &quiet);
    controls.wind.bearing_degrees = Some(180.);
    let offshore = run(domain(), &controls, &quiet);
    let range = |c: &Climate| c.thermal.sample(inland).unwrap().seasonal_range_c;
    assert!(range(&onshore) + 2. < range(&offshore));
    // A warm current wake offshore warms the shore beside it.
    let wake = |p: Point| ClimateForcing {
        pressure_wake: if p[0] < 200_000. { 0.85 } else { 0. },
        ..Default::default()
    };
    let warm = run(domain(), &ClimateControls::default(), &wake);
    let plain = run(domain(), &ClimateControls::default(), &quiet);
    let shore = [230_000., 300_000.];
    let mean = |c: &Climate| c.thermal.sample(shore).unwrap().mean_c;
    assert!(mean(&warm) > mean(&plain) + 1.5);
}
/// Wind over a 6000 by 3000 km world whose land lies west of `west` and east of `east`,
/// with `relief` metres of extra ground at each point of land.
fn air(west: f64, east: f64, relief: impl Fn(Point) -> f64) -> (Wind, impl Fn(f64) -> f64) {
    let b = Bounds(0., 0., 6_000_000., 3_000_000.);
    let d = ClimateDomain::fixture(b, 50_000., None, |p| {
        let coast = (west - p[0]).max(p[0] - east);
        [if coast > 0. { 200. + relief(p) } else { -4000. }, coast]
    });
    let row = move |lat| crate::scale::Geography::default().northing(b, lat);
    let wind = wind(
        &d,
        &Upstream::of(Wind::ID),
        3,
        &WindControls::default(),
        None,
    )
    .unwrap();
    (wind, row)
}
#[test]
fn winds_follow_pressure_belts_ocean_highs_and_ridges() {
    let flat = |_| 0.;
    // Trades blow west and toward the equator; westerlies blow east.
    let (ocean, row) = air(-1., 7e6, flat);
    let at = |lat| ocean.sample([3_000_000., row(lat)]).unwrap().vector;
    let (north_trade, south_trade, westerly) = (at(15.), at(-15.), at(48.));
    assert!(
        north_trade[0] < 0. && north_trade[1] < 0.,
        "{north_trade:?}"
    );
    assert!(
        south_trade[0] < 0. && south_trade[1] > 0.,
        "{south_trade:?}"
    );
    assert!(westerly[0] > 0., "{westerly:?}");
    let speed = |y: f64| {
        let v = ocean.sample([2_500_000., y]).unwrap().vector;
        v[0].hypot(v[1])
    };
    // A subtropical calm lies between the trades and the westerlies.
    let band = |a: f64, b: f64| -> Vec<f64> {
        (0..=100)
            .map(|k| speed(row(a + (b - a) * f64::from(k) / 100.)))
            .collect()
    };
    let calm = band(20., 40.).into_iter().fold(f64::INFINITY, f64::min);
    let strong = band(10., 50.).into_iter().fold(0., f64::max);
    assert!(calm < 0.5 * strong, "calm {calm} against {strong}");
    // The wind turns about across the calm, but between two stations its speed never
    // falls below both of theirs, as a false calm line drawn by cancelling components.
    let rows = (row(20.) / 50_000.).floor() as i32..(row(40.) / 50_000.).ceil() as i32;
    for r in rows {
        let (a, b) = (f64::from(r) * 50_000., f64::from(r + 1) * 50_000.);
        let between = speed((a + b) / 2.);
        assert!(
            between > 0.9 * speed(a).min(speed(b)),
            "speed {between} between stations of {} and {}",
            speed(a),
            speed(b)
        );
    }
    // A subtropical ocean between continents holds a high the wind turns clockwise about.
    let (basin, row) = air(1_500_000., 4_500_000., flat);
    let west_side = basin.sample([1_900_000., row(27.)]).unwrap().vector;
    let east_side = basin.sample([4_100_000., row(27.)]).unwrap().vector;
    assert!(
        west_side[1] > 0. && west_side[1] > east_side[1] + 0.3,
        "{west_side:?} {east_side:?}"
    );
    // A wide ocean holds its own high: the flow turns about it even far from any land.
    let (wide, row) = air(400_000., 5_600_000., flat);
    let flank = |xs: [f64; 3]| {
        xs.iter()
            .map(|&x| wide.sample([x, row(31.)]).unwrap().vector[1])
            .sum::<f64>()
            / 3.
    };
    let west_side = flank([1_200_000., 2_000_000., 2_600_000.]);
    let east_side = flank([3_400_000., 4_000_000., 4_800_000.]);
    assert!(
        west_side > 0.15 && east_side < 0. && west_side - east_side > 0.4,
        "{west_side} {east_side}"
    );
    // A north-south ridge turns the westerlies to run along it.
    let ridge = |p: Point| 2500. * (-((p[0] - 3_000_000.) / 120_000.).powi(2)).exp();
    let (land, row) = air(7e6, -1., flat);
    let (range, _) = air(7e6, -1., ridge);
    let foot = [2_850_000., row(48.)];
    let across = |w: &Wind| {
        let v = w.sample(foot).unwrap().vector;
        v[0] / v[0].hypot(v[1])
    };
    assert!(
        across(&range) < across(&land) - 0.2,
        "{} vs {}",
        across(&range),
        across(&land)
    );
}
#[test]
fn gyres_run_swift_western_currents_and_upwell_on_eastern_shores() {
    let k = NativeGeos::new(0.1).unwrap();
    let b = Bounds(0., 0., 6_000_000., 3_000_000.);
    let (west, east) = (1_500_000., 4_500_000.);
    let water = rectangle(Bounds(west, 0., east, 3_000_000.));
    let d = ClimateDomain::fixture(b, 50_000., Some(water), |p| {
        let coast = (west - p[0]).max(p[0] - east);
        [if coast > 0. { 200. } else { -4000. }, coast]
    });
    let row = |lat| crate::scale::Geography::default().northing(b, lat);
    let c = testing::run(&k, &d, &ClimateControls::default(), None);
    let flow = |x: f64, lat| c.ocean.sample([x, row(lat)]).unwrap();
    let across = |from: f64, to: f64, lat| -> Vec<f64> {
        (0..=8)
            .map(|n| flow(from + (to - from) * f64::from(n) / 8., lat).vector[1])
            .collect()
    };
    for (lat, pole) in [(30., 1.), (-30., -1.)] {
        // Poleward along the western shore, swift and narrow; toward the equator through
        // the interior and along the eastern shore, slow and broad.
        let western = across(west + 50_000., west + 450_000., lat);
        let interior = across(2_600_000., 3_400_000., lat);
        let eastern = across(east - 450_000., east - 50_000., lat);
        let strongest = |v: &[f64]| v.iter().map(|x| x * pole).fold(f64::MIN, f64::max);
        let weakest = |v: &[f64]| v.iter().map(|x| x * pole).fold(f64::MAX, f64::min);
        let mean = |v: &[f64]| v.iter().map(|x| x * pole).sum::<f64>() / v.len() as f64;
        assert!(strongest(&western) > 0., "western {western:?} at {lat}");
        assert!(mean(&interior) < 0., "interior {interior:?} at {lat}");
        assert!(
            strongest(&western) > 2. * -weakest(&eastern),
            "western {western:?} eastern {eastern:?} at {lat}"
        );
        // Warm water rides the western current; cold water rises off the eastern shore.
        let (w, e) = (flow(west + 50_000., lat), flow(east - 50_000., lat));
        assert!(
            w.warm_wake > e.warm_wake + 0.2,
            "{} vs {}",
            w.warm_wake,
            e.warm_wake
        );
        // An ordinary warm current is no storm track: its warmth reaches the rain through
        // the water's temperature.
        let storm = c.ocean.storm([west + 50_000., row(lat)]);
        assert!(storm < 0.05, "storm {storm} over a warm current at {lat}");
        assert!(
            e.upwelling > w.upwelling + 0.1,
            "{} vs {}",
            e.upwelling,
            w.upwelling
        );
        // Poleward of the high, water carried up the western shore is far warmer than the
        // water brought down the eastern shore at the same latitude.
        let poleward = lat + 6. * pole;
        let (w, e) = (
            flow(west + 50_000., poleward),
            flow(east - 50_000., poleward),
        );
        assert!(
            w.temperature_c > e.temperature_c + 4.,
            "{} vs {} at {poleward}",
            w.temperature_c,
            e.temperature_c
        );
        // The air over the sea takes the water's warmth or chill, so the ocean is not one
        // band of temperature from shore to shore.
        let air = |x: f64| c.thermal.sample([x, row(poleward)]).unwrap().mean_c;
        let (warm, cold) = (air(west + 50_000.), air(east - 50_000.));
        assert!(
            warm > cold + 4.,
            "air {warm} over the west, {cold} over the east"
        );
    }
}
/// Climate over a 6000 by 3000 km world of open sea, under the given wind and source
/// influence, with a reader of annual rain at an easting and a latitude.
fn open_sea(
    controls: &ClimateControls,
    forcing: &dyn Fn(Point) -> ClimateForcing,
) -> impl Fn(f64, f64) -> f64 {
    let b = Bounds(0., 0., 6_000_000., 3_000_000.);
    let d = ClimateDomain::fixture(b, 60_000., Some(rectangle(b)), |_| [-4000., -1e7]);
    let c = run(d, controls, forcing);
    move |x, lat| {
        let y = crate::scale::Geography::default().northing(b, lat);
        c.moisture.sample([x, y]).unwrap().annual_mm
    }
}
#[test]
fn rain_falls_where_air_rises_and_over_warm_water() {
    // The subpolar low out-rains the subtropical high over colder water.
    let rain = open_sea(&ClimateControls::default(), &quiet);
    let (high, low) = (rain(3_000_000., 30.), rain(3_000_000., 56.));
    assert!(low > 1.3 * high, "low {low} high {high}");
    // Air carried poleward rises and rains; air carried toward the equator sinks and dries.
    let mut controls = ClimateControls::default();
    controls.wind.bearing_degrees = Some(90.);
    let poleward = open_sea(&controls, &quiet)(3_000_000., 40.);
    controls.wind.bearing_degrees = Some(270.);
    let equatorward = open_sea(&controls, &quiet)(3_000_000., 40.);
    assert!(
        poleward > 1.5 * equatorward,
        "poleward {poleward} equatorward {equatorward}"
    );
    // Water chilled by rising from the deep gives the air less to rain.
    let chilled = |_| ClimateForcing {
        pressure_upwelling: 1.,
        ..Default::default()
    };
    let cold = open_sea(&ClimateControls::default(), &chilled)(3_000_000., 50.);
    let warm = open_sea(&ClimateControls::default(), &quiet)(3_000_000., 50.);
    assert!(warm > 1.2 * cold, "warm {warm} cold {cold}");
}
#[test]
fn a_vein_between_stations_still_warms_its_ground() {
    // Stations stand every 15 km; the vein runs between two of them.
    let vein = |p: Point| ClimateForcing {
        fire_warming_c: if (p[0] - 922_500.).abs() < 4_000. {
            6.
        } else {
            0.
        },
        ..Default::default()
    };
    let warmed = thermal(domain(), &ThermalControls::default(), &vein);
    let plain = thermal(domain(), &ThermalControls::default(), &quiet);
    let at = |t: &Thermal| t.sample([922_500., 300_000.]).unwrap().mean_c;
    assert!(
        at(&warmed) > at(&plain) + 3.,
        "{} vs {}",
        at(&warmed),
        at(&plain)
    );
}
#[test]
fn interiors_take_the_rain_of_the_air_above_them() {
    let k = NativeGeos::new(0.1).unwrap();
    let b = Bounds(0., 0., 6_000_000., 3_000_000.);
    let (west, east) = (1_500_000., 4_500_000.);
    let water = k
        .overlay(
            &rectangle(b),
            &rectangle(Bounds(west, 0., east, 3_000_000.)),
            Overlay::Difference,
        )
        .unwrap()
        .unwrap();
    // Lowland rising gently from the shore, so no coast gains a windward wall.
    let d = ClimateDomain::fixture(b, 60_000., Some(water), |p| {
        let coast = (p[0] - west).min(east - p[0]);
        [
            if coast > 0. {
                20. + coast * 2e-4
            } else {
                -4000.
            },
            coast,
        ]
    });
    let c = testing::run(&k, &d, &ClimateControls::default(), None);
    let aridity = |x: f64, lat| {
        let y = crate::scale::Geography::default().northing(b, lat);
        c.moisture.sample([x, y]).unwrap().aridity
    };
    // Under the equatorial trough the air keeps rising and raining 1500 km inland; under
    // the subtropical high it sinks, and an interior as far from the sea is a desert.
    let (humid, desert) = (aridity(3_000_000., 4.), aridity(3_000_000., 26.));
    assert!(humid < 0.3, "trough interior aridity {humid}");
    assert!(desert > 0.5, "high interior aridity {desert}");
}
/// Climate over a 6000 by 3000 km world, sea west of 1000 km and low land east of it,
/// under the given source influence.
fn sea_and_land(forcing: &dyn Fn(Point) -> ClimateForcing) -> Climate {
    let b = Bounds(0., 0., 6_000_000., 3_000_000.);
    let water = rectangle(Bounds(0., 0., 1_000_000., 3_000_000.));
    let d = ClimateDomain::fixture(b, 60_000., Some(water), |p| {
        let coast = p[0] - 1_000_000.;
        [if coast > 0. { 300. } else { -4000. }, coast]
    });
    run(d, &ClimateControls::default(), forcing)
}
#[test]
fn fire_country_draws_rain_and_aurora_ground_holds_a_dry_high() {
    let b = Bounds(0., 0., 6_000_000., 3_000_000.);
    let site = [
        1_400_000.,
        crate::scale::Geography::default().northing(b, 25.),
    ];
    let near = move |p: Point| (p[0] - site[0]).hypot(p[1] - site[1]) < 250_000.;
    let fire = |p| ClimateForcing {
        fire_warming_c: if near(p) { 5. } else { 0. },
        ..Default::default()
    };
    let aurora = |p| ClimateForcing {
        aurora: if near(p) { 1. } else { 0. },
        ..Default::default()
    };
    let read = |c: Climate| {
        (
            c.wind.sample(site).unwrap().deep_pressure,
            c.moisture.sample(site).unwrap().annual_mm,
        )
    };
    let (pressure, rain) = read(sea_and_land(&quiet));
    let (low, wet) = read(sea_and_land(&fire));
    let (high, dry) = read(sea_and_land(&aurora));
    assert!(low < pressure - 1., "fire {low} against {pressure}");
    assert!(wet > 1.4 * rain, "fire {wet} mm against {rain}");
    assert!(high > pressure + 1., "aurora {high} against {pressure}");
    assert!(dry < 0.75 * rain, "aurora {dry} mm against {rain}");
}
/// Temperature on a 3000 km square, land between `west` and `east` metres, with extra
/// relief around a station at `site`.
fn heat(west: f64, east: f64, site: Point, relief: impl Fn(f64) -> f64) -> Thermal {
    let b = Bounds(0., 0., 3_000_000., 3_000_000.);
    let d = ClimateDomain::fixture(b, 30_000., None, |p| {
        let coast = (p[0] - west).min(east - p[0]);
        let r = (p[0] - site[0]).hypot(p[1] - site[1]);
        [if coast > 0. { 200. + relief(r) } else { -3000. }, coast]
    });
    thermal(d, &ThermalControls::default(), &quiet)
}
#[test]
fn interiors_basins_plateaus_and_downwind_coasts_shape_temperature() {
    let row = |lat| crate::scale::Geography::default().northing(Bounds(0., 0., 3e6, 3e6), lat);
    let flat = |_| 0.;
    let at = |t: &Thermal, p| t.sample(p).unwrap();
    // Interiors bake in the subtropics and freeze toward the poles, against the middle of a
    // strip of land the sea air reaches across.
    for (lat, sign) in [(24., 1.), (60., -1.)] {
        let p = [1_500_000., row(lat)];
        let wide = at(&heat(300_000., 2_700_000., p, flat), p).mean_c;
        let thin = at(&heat(1_400_000., 1_600_000., p, flat), p).mean_c;
        assert!(
            sign * (wide - thin) > 1.5,
            "interior {wide} vs strip {thin} at {lat}°"
        );
    }
    // Sea air reaches farther inland downwind: westerlies at 45° carry it east.
    let p = [1_500_000., row(45.)];
    let sea_west = at(&heat(1_200_000., 3e9, p, flat), p).seasonal_range_c;
    let sea_east = at(&heat(-3e9, 1_800_000., p, flat), p).seasonal_range_c;
    assert!(
        sea_west + 2. < sea_east,
        "downwind {sea_west} vs upwind {sea_east}"
    );
    // A broad plateau warms the air above it more than an isolated peak of the same height.
    let p = [1_500_000., row(10.)];
    let plateau = heat(300_000., 2_700_000., p, |r| {
        1800. * smooth((300_000. - r) / 60_000.)
    });
    let peak = heat(300_000., 2_700_000., p, |r| {
        1800. * (-(r / 40_000.).powi(2)).exp()
    });
    assert!(at(&plateau, p).mean_c > at(&peak, p).mean_c + 1.5);
    // A basin holds the extreme of its latitude and swings more through the year.
    let rim = |r: f64| 800. * smooth((r - 120_000.) / 150_000.) * smooth((420_000. - r) / 80_000.);
    for (lat, sign) in [(24., 1.), (60., -1.)] {
        let p = [1_500_000., row(lat)];
        let basin = at(&heat(300_000., 2_700_000., p, rim), p);
        let plain = at(&heat(300_000., 2_700_000., p, flat), p);
        assert!(
            sign * (basin.mean_c - plain.mean_c) > 1.2,
            "basin at {lat}°"
        );
        assert!(basin.seasonal_range_c > plain.seasonal_range_c + 2.);
    }
}
#[test]
fn a_narrow_open_strait_exchanges_water_between_return_loops() {
    let k = NativeGeos::new(0.1).unwrap();
    let left = rectangle(Bounds(20_000., 60_000., 490_000., 540_000.));
    let right = rectangle(Bounds(570_000., 60_000., 1_060_000., 540_000.));
    let strait = rectangle(Bounds(480_000., 285_000., 580_000., 315_000.));
    let sea = k.union_all(&[left, right, strait]).unwrap().unwrap();
    let d = ClimateDomain::fixture(FRAME, STEP, Some(sea.clone()), |_| [-300., -5000.]);
    let wind = wind(
        &d,
        &Upstream::of(Wind::ID),
        1,
        &WindControls::default(),
        None,
    )
    .unwrap();
    let up = Upstream::of(Ocean::ID).with(&wind);
    let ocean = ocean_circulation(&k, &d, &up, 5, &CurrentControls::default(), None).unwrap();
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

#[test]
fn local_climate_produces_windy_precipices_cold_wet_hollows_and_flat_parent_handoff() {
    let k = NativeGeos::new(0.01).unwrap();
    // 10 km x 10 km northern-hemisphere local domain at ~45°N with:
    // - open flat plain in the west (x = 1500, y = 5000)
    // - steep N-S ridge crest / precipice at x = 4500 with a gap/pass at y = 5000
    // - deep enclosed hollow / sinkhole at (7500, 7500)
    // - E-W ridge at y = 2500 giving south-facing (warm sun-trap) vs north-facing (shaded) slopes
    let b = Bounds(0., 0., 10_000., 10_000.);
    let mut d = ClimateDomain::fixture(b, 250., None, |p| {
        let base = 400.;
        // N-S ridge with a pass at y = 5000
        let ridge_x = (-((p[0] - 4_500.) / 650.).powi(2)).exp();
        let pass_cut = 1. - 0.72 * (-((p[1] - 5_000.) / 700.).powi(2)).exp();
        let ridge = 260. * ridge_x * pass_cut;
        // Enclosed cold hollow centered at (7500, 7500)
        let hollow_r = (p[0] - 7_500.).hypot(p[1] - 7_500.);
        let hollow = -180. * (-(hollow_r / 750.).powi(2)).exp();
        // E-W sunny/shaded hill centered at (7500, 2500)
        let hill_r = ((p[0] - 7_500.) / 1400.).hypot((p[1] - 2_500.) / 650.);
        let hill = 220. * (-(hill_r).powi(2)).exp();
        [base + ridge + hollow + hill, 60_000.]
    });
    // Place the local domain in mid-northern latitudes (~45°N) so south-facing slopes face the equator.
    d.world = crate::scale::WorldFrame {
        bounds: Bounds(0., -2_250_000., 6_000_000., 750_000.),
        geography: None,
    };
    let mut controls = ClimateControls::default();
    controls.wind.bearing_degrees = Some(0.); // steady westerly wind blowing east (+x)
    let local = run(d, &controls, &quiet);

    let speed = |p: Point| {
        let v = local.wind.sample(p).unwrap().vector;
        v[0].hypot(v[1])
    };
    let plain_w = speed([1_500., 5_000.]);
    let precipice_w = speed([4_500., 7_500.]);
    let pass_w = speed([4_500., 5_000.]);
    let lee_w = speed([5_200., 7_500.]);
    assert!(
        precipice_w > plain_w * 1.15,
        "exposed ridge precipice ({precipice_w:.2}) must blow harder than open plain ({plain_w:.2})"
    );
    assert!(
        pass_w > plain_w * 1.05,
        "mountain pass ({pass_w:.2}) must accelerate channeled wind above plain ({plain_w:.2})"
    );
    assert!(
        lee_w < precipice_w * 0.65,
        "sheltered lee ({lee_w:.2}) must be markedly calmer than precipice ({precipice_w:.2})"
    );

    // Wet cold hollow vs. its surrounding rim: colder, foggier, and less arid (damper).
    let hollow_t = local.thermal.sample([7_500., 7_500.]).unwrap().mean_c;
    let rim_t = local.thermal.sample([6_200., 7_500.]).unwrap().mean_c;
    let hollow_m = local.moisture.sample([7_500., 7_500.]).unwrap();
    let rim_m = local.moisture.sample([6_200., 7_500.]).unwrap();
    assert!(
        hollow_t < rim_t - 1.2,
        "enclosed local hollow ({hollow_t:.2}°C) must pool cold air below its rim ({rim_t:.2}°C)"
    );
    assert!(
        hollow_m.fog > rim_m.fog + 0.15,
        "wet cold hollow must hold markedly more mist/fog ({:.2} vs {:.2})",
        hollow_m.fog,
        rim_m.fog
    );
    assert!(
        hollow_m.aridity < rim_m.aridity,
        "wet cold hollow must be less arid ({:.3}) than surrounding rim ({:.3})",
        hollow_m.aridity,
        rim_m.aridity
    );

    // Equator-facing (south) slope vs. shaded pole-facing (north) slope at the same height.
    let south_t = local.thermal.sample([7_500., 2_000.]).unwrap().mean_c;
    let north_t = local.thermal.sample([7_500., 3_000.]).unwrap().mean_c;
    assert!(
        south_t > north_t + 1.0,
        "equator-facing slope ({south_t:.2}°C) must be warmer than shaded pole-facing slope ({north_t:.2}°C)"
    );

    // Flattened O(1) parent handoff: nested regional fields never stack recursive boundaries.
    let world = run(domain(), &ClimateControls::default(), &quiet);
    let c1_bounds = Bounds(120_000., 170_000., 600_000., 418_000.);
    let sea1 = k
        .overlay(&rectangle(c1_bounds), &coast(), Overlay::Intersection)
        .unwrap();
    let d1 = ClimateDomain::fixture(c1_bounds, 10_000., sea1, relief);
    let r1 = testing::run(&k, &d1, &ClimateControls::default(), Some(&world));
    let c2_bounds = Bounds(220_000., 220_000., 420_000., 360_000.);
    let sea2 = k
        .overlay(&rectangle(c2_bounds), &coast(), Overlay::Intersection)
        .unwrap();
    let d2 = ClimateDomain::fixture(c2_bounds, 4_000., sea2, relief);
    let r2 = testing::run(&k, &d2, &ClimateControls::default(), Some(&r1));
    assert!(
        r2.thermal
            .field
            .boundary
            .as_ref()
            .is_some_and(|b| b.0.boundary.is_none()),
        "nested regional climate fields must flatten parent boundary to O(1) depth"
    );
}
