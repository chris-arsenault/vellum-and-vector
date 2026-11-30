use atlas_chance::chance::*;
use atlas_map::Bounds;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn seed(i: i32) -> Chance {
    Chance::named(i, "field model tests")
}
fn moments(values: &[f64]) -> (f64, f64) {
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    (
        mean,
        values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n,
    )
}

#[test]
fn gradients_agree_with_finite_differences_and_curl_has_zero_divergence() {
    let g = Gradient::new(seed(8), 7.).unwrap();
    let h = 1e-4;
    for [x, y] in [[-2.4, 7.3], [0., 0.], [7., -8.], [4.2, 13.]] {
        let at = g.sample([x, y]);
        let (east, west, north, south) = (
            g.sample([x + h, y]),
            g.sample([x - h, y]),
            g.sample([x, y + h]),
            g.sample([x, y - h]),
        );
        assert!((at.derivative[0] - (east.value - west.value) / (2. * h)).abs() < 1e-7);
        assert!((at.derivative[1] - (north.value - south.value) / (2. * h)).abs() < 1e-7);
        let div = (east.curl()[0] - west.curl()[0] + north.curl()[1] - south.curl()[1]) / (2. * h);
        assert!(div.abs() < 1e-7);
    }
}
#[test]
fn sites_measure_true_distances_and_fractal_spectra_lose_unresolved_detail() {
    let cells = Cellular::new(seed(9), 12.).unwrap();
    for i in 0..180 {
        let p = [0.62 * i as f64 - 19., -0.27 * i as f64];
        let hit = cells.sample(p);
        assert!((hit.nearest - (p[0] - hit.site[0]).hypot(p[1] - hit.site[1])).abs() < 1e-10);
        assert!(hit.nearest <= hit.second && cells.sample(hit.site).nearest < 1e-10);
        let other = cells.sample([p[0] + 0.03, p[1]]);
        assert!((hit.second - other.second).abs() <= 0.0300001);
    }
    let variation = |hurst, span| {
        let f = Fractal::new(seed(7), 50., 7, 2., hurst, FractalShape::Fbm).unwrap();
        (0..600)
            .map(|i| {
                let p = [i as f64 * 0.91, 16.2];
                (f.sample(p, span) - f.sample([p[0] + 0.55, p[1]], span)).abs()
            })
            .sum::<f64>()
    };
    assert!(variation(0.25, 0.) > 2. * variation(1.3, 0.));
    assert!(variation(0.25, 4.) < 0.5 * variation(0.25, 0.));
}
#[test]
fn directional_impulses_follow_the_guide_and_overlapping_windows_agree() {
    let g = |bounds| {
        Gabor::conditioned(
            seed(1),
            bounds,
            9.,
            0.012,
            GaborControl {
                bearing: Field::raster(
                    [0., std::f64::consts::FRAC_PI_2],
                    [2, 1],
                    [20., 0.],
                    [40., 1.],
                    [Edge::Clamp; 2],
                )
                .unwrap(),
                wavelength: 7.0.into(),
                amplitude: 1.0.into(),
            },
        )
        .unwrap()
    };
    let all = g(Bounds(-65., -10., 130., 45.));
    let part = g(Bounds(-1., 0., 110., 30.));
    let differences = |left: f64| {
        let mut change = [0.; 2];
        for i in 0..400 {
            let (x, y) = (left + (i % 20) as f64, (i / 20) as f64);
            let v = all.sample([x, y]).unwrap();
            assert!((part.sample([x, y]).unwrap() - v).abs() < 1e-12);
            change[0] += (all.sample([x + 1., y]).unwrap() - v).abs();
            change[1] += (all.sample([x, y + 1.]).unwrap() - v).abs();
        }
        change
    };
    let (a, b) = (differences(0.), differences(80.));
    assert!(a[0] > 3. * a[1] && b[1] > 3. * b[0], "{a:?} {b:?}");
}
#[test]
fn conditioned_draws_have_the_predicted_posterior_mean_and_variance() {
    let spectrum = GaussianSpectrum::new(seed(98), [10., 30.], 0., 80).unwrap();
    let p = [2., 3.];
    let q = [13., 3.];
    let rho = spectrum.covariance(p, q);
    assert!(spectrum.covariance(p, [2., 14.]) > rho);
    let pin = Observation {
        point: p,
        value: 1.5,
        deviation: 0.5,
    };
    let mut samples = vec![];
    for i in 0..900 {
        samples.push(spectrum.draw(seed(i), &[pin]).unwrap().sample(q));
    }
    let (mean, var) = moments(&samples);
    assert!((mean - rho * 1.5 / 1.25).abs() < 0.09, "{mean}");
    assert!((var - (1. - rho * rho / 1.25)).abs() < 0.10, "{var}");
    let exact = Observation {
        deviation: 0.,
        ..pin
    };
    let other = Observation {
        point: q,
        value: -0.8,
        ..exact
    };
    let draw = spectrum.draw(seed(13), &[exact, other]).unwrap();
    assert!((draw.sample(p) - 1.5).abs() < 1e-10 && (draw.sample(q) + 0.8).abs() < 1e-10);
    assert!(spectrum.draw(seed(13), &[exact, exact]).is_err());
}

#[test]
fn raster_inpainting_preserves_pins_and_recovers_the_exemplars_direction() {
    let width = 11;
    let bars = |x: usize| if x % 4 < 2 { -1. } else { 1. };
    let known: Vec<_> = (0..width * width)
        .map(|i| (i / width == 0).then_some(bars(i % width)))
        .collect();
    let variation = |transposed| {
        let source: Vec<_> = (0..36)
            .map(|i| bars(if transposed { i / 6 } else { i % 6 }))
            .collect();
        let model = PatchPrior::from_exemplar(&source, 6, 3, 1).unwrap();
        let map = model
            .inpaint(seed(1), width, &known, &[1.2, 0.7, 0.35, 0.16, 0.07], 16)
            .unwrap();
        for (i, fixed) in known.iter().enumerate() {
            if let Some(v) = fixed {
                assert_eq!(map[i], *v);
            }
        }
        let mut gradient = [0.; 2];
        for y in 3..width - 1 {
            for x in 1..width - 1 {
                let i = y * width + x;
                gradient[0] += (map[i + 1] - map[i]).abs();
                gradient[1] += (map[i + width] - map[i]).abs();
            }
        }
        gradient
    };
    let (v, h) = (variation(false), variation(true));
    assert!(v[0] > 1.8 * v[1] && h[1] > 1.8 * h[0], "{v:?} {h:?}");
}

#[test]
fn coarse_patch_support_carries_a_broad_trend_across_a_gap_on_an_odd_rectangle() {
    let (width, height) = (25, 21);
    let field: Vec<_> = (0..width * height)
        .map(|i| ((i / width) as f64 - 10.) / 5.)
        .collect();
    let known: Vec<_> = field
        .iter()
        .enumerate()
        .map(|(i, v)| (!(8..17).contains(&(i % width))).then_some(*v))
        .collect();
    let prior = PatchPyramid::from_exemplar(&field, width, 3, 2, 3).unwrap();
    let single = PatchPrior::from_exemplar(&field, width, 3, 2).unwrap();
    let schedule = [1., 0.5, 0.24, 0.1];
    let coarse = prior
        .inpaint(seed(3), width, &known, &schedule, 10)
        .unwrap();
    let local = single
        .inpaint(seed(3), width, &known, &schedule, 10)
        .unwrap();
    let gap_error = |draw: &[f64]| {
        (0..height)
            .map(|y| {
                let i = y * width + 12;
                (field[i] - draw[i]).abs()
            })
            .sum::<f64>()
            / height as f64
    };
    assert!(
        gap_error(&coarse) < 0.5 * gap_error(&local),
        "coarse {}, local {}",
        gap_error(&coarse),
        gap_error(&local)
    );
    assert!(coarse
        .iter()
        .zip(&known)
        .all(|(v, k)| k.is_none_or(|p| p == *v)));
    assert!(PatchPyramid::from_exemplar(&field, width, 3, 2, 6).is_err());
}
