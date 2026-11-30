use atlas_chance::chance::Chance;
use atlas_map::Bounds;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn a_bridge_respects_endpoints_retains_coarse_geometry_and_has_bridge_covariance() {
    let mut cross = 0.;
    for i in 0..1500 {
        let points = roll(i).brownian_bridge([0., 0.], [40., 0.], 3, 2.).unwrap();
        let coarse = roll(i).brownian_bridge([0., 0.], [40., 0.], 1, 2.).unwrap();
        assert_eq!(
            [points[0], points[4], points[8]],
            [coarse[0], coarse[1], coarse[2]]
        );
        cross += points[2][1] * points[4][1];
    }
    // 16 * (min(1/4,1/2) - 1/4 * 1/2) = 2.
    assert!((cross / 1500. - 2.).abs() < 0.25);
}
fn roll(i: i32) -> Chance {
    Chance::named(i, "event tests")
}

#[test]
fn unequal_point_rates_set_both_mean_count_and_count_variance() {
    let mut counts = [0.; 2];
    let mut squares = 0.;
    let n = 1800;
    for trial in 0..n {
        let events = roll(trial)
            .poisson_points(3, Bounds(0., 0., 4., 2.), 2., |p| {
                if p[0] < 2. {
                    0.5
                } else {
                    2.
                }
            })
            .unwrap();
        squares += (events.len() as f64).powi(2);
        for p in events {
            counts[usize::from(p[0] >= 2.)] += 1.;
        }
    }
    let means = counts.map(|v| v / f64::from(n));
    assert!(
        (means[0] - 2.).abs() < 0.16 && (means[1] - 8.).abs() < 0.27,
        "{means:?}"
    );
    let var = squares / f64::from(n) - (means[0] + means[1]).powi(2);
    assert!((var - 10.).abs() < 1.3, "{var}");
    assert!(roll(1)
        .poisson_points(0, Bounds(0., 0., 10., 10.), 1., |_| 2.)
        .is_err());
}

#[test]
fn weighted_order_has_the_successive_probabilities_of_sampling_without_replacement() {
    let items = [(1, 1.), (2, 3.), (3, 6.), (4, 0.)];
    let mut first = 0;
    let mut ordered_pair = 0;
    for i in 0..5000 {
        let order = roll(i).weighted_sample(items, 3).unwrap();
        assert!(!order.contains(&4) && order[0] != order[1]);
        if order[0] == 3 {
            first += 1;
            ordered_pair += usize::from(order[1] == 2);
        }
    }
    assert!((first as f64 / 5000. - 0.6).abs() < 0.035);
    assert!((ordered_pair as f64 / first as f64 - 0.75).abs() < 0.035);
    assert!(roll(0).weighted_sample([(1, 0.), (1, 1.)], 2).is_err());
    assert!(roll(0).weighted([0., 0.], |v| [*v, 0.], |v| *v).is_none());
}

#[test]
fn mean_reversion_has_the_continuous_time_transition_moments() {
    let keep = (-0.7_f64).exp();
    let n = 2400;
    let mut sum = 0.;
    let mut squares = 0.;
    for i in 0..n {
        let x = roll(i)
            .stream(8)
            .mean_reverting(4., 1., 2., 7., 10.)
            .unwrap();
        sum += x;
        squares += x * x;
    }
    let mean = sum / f64::from(n);
    assert!((mean - (1. + 3. * keep)).abs() < 0.1);
    assert!((squares / f64::from(n) - mean * mean - 4. * (1. - keep * keep)).abs() < 0.24);
}
