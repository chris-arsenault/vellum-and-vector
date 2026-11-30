use atlas_chance::chance::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn seed(i: i32) -> Chance {
    Chance::named(i, "conditioned models")
}

#[test]
fn raster_sockets_resolve_in_physical_coordinates() {
    let height = Field::raster(
        [0., 3., 6., 4., 7., 10.],
        [3, 2],
        [-3., 0.],
        [3., 2.],
        [Edge::Repeat, Edge::Clamp],
    )
    .unwrap();
    let sources = FieldInputs::new([("height", height.clone()), ("moisture", 2.0.into())]).unwrap();
    assert!(sources.get("unknown").is_err());
    assert!(FieldInputs::new([("a", height.clone()), ("a", height.clone())]).is_err());
    let slope = sources.get("height").unwrap().derivative(0, 0.1).unwrap();
    let combined = Field::weighted(
        0.5,
        [
            (2., slope),
            (1., height.clone().product(sources.get("moisture").unwrap())),
        ],
    );
    assert!((combined.sample([-1.5, 1.]) - 9.5).abs() < 1e-10);
    assert!((height.sample([-4.5, 10.]) - 7.).abs() < 1e-10);
    assert!(Field::raster([0.], [usize::MAX, 2], [0.; 2], [1.; 2], [Edge::Clamp; 2]).is_err());
}

#[test]
fn polynomial_holds_field_values_in_the_recurrence() {
    let m = PolynomialFractal::mandelbrot(80).unwrap();
    let mut orbit = m.sampler();
    for z in [[0., 0.], [-1., 0.], [-2., 0.]] {
        assert!(orbit([0.; 2], z).unwrap().is_none());
    }
    assert!(orbit([0.; 2], [0.5, 0.5]).unwrap().is_some());
    // At z=1 the unforced monic quartic is fixed. Excite each one of the eight
    // named coefficient rasters separately, keeping the starting point fixed.
    for driven in 0..=8 {
        let inputs = FieldInputs::new((0..8).map(|k| {
            let values = if k == driven { [0., 3.] } else { [0.; 2] };
            (
                k.to_string(),
                Field::raster(values, [2, 1], [0.; 2], [1.; 2], [Edge::Clamp; 2]).unwrap(),
            )
        }))
        .unwrap();
        let terms = (0..4)
            .map(|k| {
                [
                    inputs.get(&(2 * k).to_string()).unwrap(),
                    inputs.get(&(2 * k + 1).to_string()).unwrap(),
                ]
            })
            .collect();
        let field = PolynomialFractal::new(OrbitPlane::Julia, terms, 20)
            .unwrap()
            .escape_field([1.0.into(), 0.0.into()]);
        assert!(field.sample([0.; 2]) > 20.);
        assert_eq!(field.sample([1., 0.]) <= 20., driven < 8);
    }
}

#[test]
fn contraction_branches_and_lissajous_have_the_declared_geometry() {
    let branch = |x, weight| AffineBranch {
        matrix: [[0.5, 0.], [0., 0.5]],
        offset: [Field::from(x), 0.0.into()],
        weight,
    };
    let system = AffineSystem::new(vec![
        branch(0., 1.0.into()),
        branch(0.5, Field::new(|p| p[0])),
    ])
    .unwrap();
    let points = |w| {
        system
            .orbit([w, 0.], [0.; 2], seed(4).stream(0))
            .unwrap()
            .skip(24)
            .take(1500)
    };
    assert!(points(0.).all(|p| p[0] == 0.));
    let mean = points(3.).map(|p| p[0]).sum::<f64>() / 1500.;
    assert!((mean - 0.75).abs() < 0.05);
    let mut unstable = branch(0., 1.0.into());
    unstable.matrix = [[0.5, 2.], [0., 0.5]];
    assert!(AffineSystem::new(vec![unstable]).is_err());
    let curve = Lissajous {
        amplitudes: [2.0.into(), 1.0.into()],
        frequencies: [3.0.into(), 2.0.into()],
        phases: [std::f64::consts::FRAC_PI_2.into(), 0.0.into()],
    }
    .curve([0.; 2])
    .unwrap();
    let p = curve(0.125);
    assert!((p[0] + 2f64.sqrt()).abs() < 1e-12 && (p[1] - 1.).abs() < 1e-12);
    for (first, next) in p.into_iter().zip(curve(1.125)) {
        assert!((first - next).abs() < 1e-12);
    }
}

#[test]
fn cascade_controls_local_log_variance_and_shared_ancestry() {
    let mut moments = [0.; 3];
    for roll in 0..512 {
        let sigma = Field::raster([0., 0.45], [2, 1], [0.; 2], [1.; 2], [Edge::Clamp; 2]).unwrap();
        let cascade =
            LognormalCascade::field(seed(roll), [0.; 2], 1., 2.0.into(), vec![sigma; 3]).unwrap();
        assert!((cascade.sample([-2., 0.]) - 2.).abs() < 1e-10);
        let x = cascade.sample([2.12, 0.12]);
        let neighbour = cascade.sample([2.39, 0.12]);
        let distant = cascade.sample([5.12, 0.12]);
        moments[0] += x;
        moments[1] += (x.ln() - neighbour.ln()).powi(2);
        moments[2] += (x.ln() - distant.ln()).powi(2);
    }
    assert!((moments[0] / 512. - 2.).abs() < 0.25);
    // Neighbouring paths share two of the three multipliers. Distant paths share none.
    assert!((moments[1] / moments[2] - 1. / 3.).abs() < 0.07);
}

fn mode_power(tile: &[f64], [w, h]: [usize; 2], k: [usize; 2]) -> f64 {
    let (mut real, mut imag) = (0., 0.);
    for (i, &v) in tile.iter().enumerate() {
        let f = ((i % w) * k[0]) as f64 / w as f64 + ((i / w) * k[1]) as f64 / h as f64;
        let (s, c) = (std::f64::consts::TAU * f).sin_cos();
        real += v * c;
        imag += v * s;
    }
    real * real + imag * imag
}

#[test]
fn periodograms_measure_requested_power_per_physical_frequency() {
    let size = [24, 15]; // non-square, odd height, physical width and height both 30.
    for spectrum in [
        PowerSpectrum::WHITE,
        PowerSpectrum::PINK,
        PowerSpectrum::BROWN,
        PowerSpectrum::BLUE,
        PowerSpectrum::VIOLET,
    ] {
        let mut power = [0.; 2];
        let mut variance = 0.;
        for roll in 0..48 {
            let tile = spectrum.tile(seed(roll), size, [1.25, 2.]).unwrap();
            variance += tile.iter().map(|v| v * v).sum::<f64>() / tile.len() as f64;
            for k in [[1, 1], [1, 2], [2, 1], [2, 2]] {
                power[0] += mode_power(&tile, size, k);
                power[1] += mode_power(&tile, size, k.map(|v| v * 3));
            }
        }
        assert!(
            (variance / 48. - 1.).abs() < 0.13,
            "beta {} second moment {}",
            spectrum.0,
            variance / 48.
        );
        let measured = (power[0] / power[1]).ln() / 3f64.ln();
        assert!(
            (measured - spectrum.0).abs() < 0.28,
            "beta {} measured {}",
            spectrum.0,
            measured
        );
    }
}
#[test]
fn freenoise_moves_whole_frames_from_the_prescribed_window() {
    let (context, stride) = (7, 4);
    let schedule = FreeNoise::new(seed(4), 38, context, stride).unwrap();
    let indices = schedule.indices();
    let bank: Vec<_> = (0..context).map(|i| [i, i + context]).collect();
    assert!(schedule.frames(&bank[..2]).is_err());
    for (frame, &i) in schedule.frames(&bank).unwrap().zip(indices) {
        assert!(std::ptr::eq(frame, &bank[i]));
    }
    assert_eq!(&indices[..context], &(0..context).collect::<Vec<_>>());
    let mut changed = false;
    for start in (context..indices.len()).step_by(stride) {
        let mut source = indices[start - context..start - context + stride].to_vec();
        let copy = &indices[start..(start + stride).min(indices.len())];
        changed |= copy != &source[..copy.len()];
        for id in copy {
            source.remove(source.iter().position(|x| x == id).unwrap());
        }
    }
    assert!(changed && FreeNoise::new(seed(1), 8, 3, 4).is_err());
    assert_eq!(FreeNoise::new(seed(1), 2, 5, 3).unwrap().indices(), &[0, 1]);
}
