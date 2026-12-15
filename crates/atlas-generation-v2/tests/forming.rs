//! The place-forming library on constructed ground: each stated behaviour with its
//! margin, over many seeds where chance decides.
use atlas_generation_v2::forming::{
    form, statistics, Extent, Favour, Ground, Place, Sample, Scattered, Seed, Style, Swell, Toll,
};
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Geometry, Position};
use atlas_spatial::geometry::NativeGeos;

const KM: f64 = 1_000.;
const MESH: f64 = 10. * KM;

fn square(km: f64) -> Geometry {
    rectangle(Bounds(0., 0., km * KM, km * KM))
}
/// A style tolled as `toll` says, every argument else plain.
fn style<'a>(
    seed: u64,
    sample: Sample<'a, [f64; 2]>,
    favour: Favour<'a, [f64; 2]>,
    toll: Toll<'a, [f64; 2]>,
) -> Style<'a, [f64; 2]> {
    Style {
        purpose: "test places",
        seed,
        mesh_m: MESH,
        detail: None,
        sample,
        favour,
        toll,
        drag: None,
        seeds: vec![],
        scattered: None,
        extent: Extent::Budget,
        pace: Swell {
            strength: 0.3,
            scale_m: 300. * KM,
        },
        warp: Swell {
            strength: 12. * KM,
            scale_m: 200. * KM,
        },
    }
}
fn at(p: [f64; 2]) -> Result<[f64; 2], String> {
    Ok(p)
}
fn even(_: &[f64; 2]) -> f64 {
    1.
}
fn open(_: &[f64; 2], _: &[f64; 2]) -> f64 {
    0.
}
fn partition(seed: u64, km2: f64) -> Style<'static, [f64; 2]> {
    Style {
        scattered: Some(Scattered { km2 }),
        extent: Extent::Partition {
            least_km2: km2 / 8.,
        },
        ..style(seed, &at, &even, &open)
    }
}
fn the_place_at(k: &NativeGeos, places: &[Place], p: [f64; 2]) -> Option<usize> {
    places
        .iter()
        .position(|pl| k.covers_points(&pl.geometry, &[Position::XY(p)]).unwrap()[0])
}

/// A partition of even ground into places of a stated size covers its ground, without
/// overlap, in about as many places as the size says, none below the least.
#[test]
fn a_partition_covers_its_ground_in_places_of_the_stated_size() {
    let k = NativeGeos::new(0.02).unwrap();
    let ground = square(1000.);
    for seed in 0..8 {
        let places = form(
            &k,
            &Ground {
                area: &ground,
                parts: &[],
            },
            &partition(seed, 40_000.),
        )
        .unwrap();
        let s = statistics(&k, &places, &ground, None, 4. * MESH).unwrap();
        assert!(
            (20..=27).contains(&s.count),
            "seed {seed}: {} places for 25",
            s.count
        );
        assert!(s.covered >= 0.99, "seed {seed}: covers {:.3}", s.covered);
        assert!(
            s.overlap_km2 <= 0.005 * 1e6,
            "seed {seed}: {:.0} km2 overlap",
            s.overlap_km2
        );
        assert!(
            s.km2[0] >= 5_000. * 0.9,
            "seed {seed}: least {:.0}",
            s.km2[0]
        );
    }
}

/// Edges settle on a boundary tolled more than the seeds stand from it: with seeds about
/// 200 km apart and a 300 km toll across x = 500 km, a place edge runs along nearly all
/// of it; untolled, much less of it.
#[test]
fn edges_settle_on_a_tolled_boundary() {
    let k = NativeGeos::new(0.02).unwrap();
    let ground = square(1000.);
    let line = Geometry::LineString {
        coordinates: vec![
            Position::XY([500. * KM, 0.]),
            Position::XY([500. * KM, 1000. * KM]),
        ],
    };
    let dear = |a: &[f64; 2], b: &[f64; 2]| {
        if (a[0] < 500. * KM) != (b[0] < 500. * KM) {
            300. * KM
        } else {
            0.
        }
    };
    let follows = |toll: Toll<'_, [f64; 2]>| {
        let mut total = 0.;
        for seed in 0..6 {
            let style = Style {
                scattered: Some(Scattered { km2: 40_000. }),
                extent: Extent::Partition { least_km2: 5_000. },
                ..style(seed, &at, &even, toll)
            };
            let places = form(
                &k,
                &Ground {
                    area: &ground,
                    parts: &[],
                },
                &style,
            )
            .unwrap();
            let s = statistics(
                &k,
                &places,
                &ground,
                Some((&line, MESH + 12. * KM)),
                4. * MESH,
            )
            .unwrap();
            total += s.follows.unwrap();
        }
        total / 6.
    };
    let (with, without) = (follows(&dear), follows(&open));
    assert!(with >= 0.85, "a dear line is followed over {with:.2} of it");
    assert!(
        with > without + 0.25,
        "followed {with:.2} dear, {without:.2} open"
    );
}

/// A budgeted place grows to its area where the ground allows; it never takes ground of
/// no favour, and behind a barrier it stops short.
#[test]
fn a_budgeted_place_grows_to_its_area_and_stops_where_the_ground_does() {
    let k = NativeGeos::new(0.02).unwrap();
    let ground = square(1000.);
    let seed = |x: f64, y: f64, km2: f64| Seed {
        at: [x * KM, y * KM],
        cause: None,
        km2,
        reach_m: f64::INFINITY,
    };
    let one = |favour: &dyn Fn(&[f64; 2]) -> f64, s: Seed| {
        let style = Style {
            seeds: vec![s],
            ..style(3, &at, favour, &open)
        };
        form(
            &k,
            &Ground {
                area: &ground,
                parts: &[],
            },
            &style,
        )
        .unwrap()
    };
    let free = one(&even, seed(500., 500., 50_000.));
    assert_eq!(free.len(), 1);
    assert!(
        (free[0].km2 - 50_000.).abs() <= 0.15 * 50_000.,
        "grew to {:.0} of 50000",
        free[0].km2
    );
    // No favour east of 600 km: nothing past it beyond the warp's pull and a step.
    let west = |s: &[f64; 2]| if s[0] < 600. * KM { 1. } else { 0. };
    let held = one(&west, seed(550., 500., 50_000.));
    let east = rectangle(Bounds((600. + 25.) * KM, 0., 1000. * KM, 1000. * KM));
    let beyond = k
        .overlay(
            &held[0].geometry,
            &east,
            atlas_map::spatial::Overlay::Intersection,
        )
        .unwrap()
        .map_or(0., |g| k.area(&g).unwrap() / 1e6);
    assert!(beyond < 1., "{beyond:.0} km2 taken on ground of no favour");
    // A pocket of 100 by 100 km: the place stops at its edge however large its budget.
    let pocket = |s: &[f64; 2]| {
        let inside =
            (450. * KM..550. * KM).contains(&s[0]) && (450. * KM..550. * KM).contains(&s[1]);
        if inside {
            1.
        } else {
            0.
        }
    };
    let short = one(&pocket, seed(500., 500., 50_000.));
    assert!(
        short[0].km2 <= 1.3 * 10_000.,
        "a pocketed place grew to {:.0}",
        short[0].km2
    );
    // With no budget, a reach of 150 km takes about the circle within it.
    let reached = one(
        &even,
        Seed {
            reach_m: 150. * KM,
            ..seed(500., 500., f64::INFINITY)
        },
    );
    let circle = std::f64::consts::PI * 150. * 150.;
    assert!(
        (reached[0].km2 - circle).abs() <= 0.25 * circle,
        "a reach of 150 km took {:.0} km2 of {circle:.0}",
        reached[0].km2
    );
}

/// Crossing that costs twice as much across the wind as along it draws places out along
/// the wind.
#[test]
fn a_crossing_that_depends_on_direction_draws_places_out_along_it() {
    let k = NativeGeos::new(0.02).unwrap();
    let ground = square(1000.);
    // Twice as long straight across a wind blowing east, more the further across.
    let windward = |_: &[f64; 2], step: [f64; 2]| 1. + step[1].abs() / step[0].hypot(step[1]);
    let style = Style {
        seeds: vec![Seed {
            at: [500. * KM, 500. * KM],
            cause: None,
            km2: 40_000.,
            reach_m: f64::INFINITY,
        }],
        drag: Some(&windward),
        ..style(5, &at, &even, &open)
    };
    let places = form(
        &k,
        &Ground {
            area: &ground,
            parts: &[],
        },
        &style,
    )
    .unwrap();
    let Bounds(w, s, e, n) = k.bounds(&places[0].geometry).unwrap();
    let ratio = (e - w) / (n - s);
    // Twice in a smooth metric; the world's pace noise blurs it.
    assert!(ratio >= 1.5, "along the wind {ratio:.2} times across it");
}

/// The warp moves edges — on average by a fair share of its pull, never further than its
/// pull — and folds none: the warped places still cover their ground without overlap.
#[test]
fn the_warp_moves_edges_within_its_pull_and_folds_none() {
    let k = NativeGeos::new(0.02).unwrap();
    let ground = square(1000.);
    let pull = 8. * KM;
    let run = |strength: f64| {
        let mut s = noisy(partition(7, 40_000.));
        s.warp = Swell {
            strength,
            scale_m: 80. * KM,
        };
        form(
            &k,
            &Ground {
                area: &ground,
                parts: &[],
            },
            &s,
        )
        .unwrap()
    };
    let (still, warped) = (run(0.), run(pull));
    assert_eq!(still.len(), warped.len());
    let mut moved = 0.;
    for (a, b) in still.iter().zip(&warped) {
        let both = k
            .overlay(
                &a.geometry,
                &b.geometry,
                atlas_map::spatial::Overlay::Intersection,
            )
            .unwrap()
            .map_or(0., |g| k.area(&g).unwrap());
        moved += k.area(&a.geometry).unwrap() + k.area(&b.geometry).unwrap() - 2. * both;
    }
    let s = statistics(&k, &warped, &ground, None, 2. * MESH).unwrap();
    // Each edge is two places' and its ground moved counts in each.
    let mean = moved / 2. / (s.edge_m / 2.);
    assert!(
        mean > 0.05 * pull && mean < pull,
        "edges moved {:.1} km on average for a pull of {:.0} km",
        mean / KM,
        pull / KM
    );
    assert!(s.covered >= 0.99 && s.overlap_km2 <= 0.005 * 1e6, "{s:?}");
}

/// Different seeds give different places; the same seed the same; moving the ground's
/// bounds by half a step moves no place inside it by more than a step.
#[test]
fn chance_varies_the_places_and_repeats_with_its_seed() {
    let k = NativeGeos::new(0.02).unwrap();
    let ground = square(1000.);
    let run = |seed: u64, ground: &Geometry| {
        form(
            &k,
            &Ground {
                area: ground,
                parts: &[],
            },
            &partition(seed, 40_000.),
        )
        .unwrap()
    };
    let (a, b, again) = (run(1, &ground), run(2, &ground), run(1, &ground));
    // At points across the ground, how much the places holding them share.
    let mut shared = 0.;
    let mut n = 0.;
    for x in (100..1000).step_by(200) {
        for y in (100..1000).step_by(200) {
            let p = [x as f64 * KM, y as f64 * KM];
            let (Some(i), Some(j)) = (the_place_at(&k, &a, p), the_place_at(&k, &b, p)) else {
                continue;
            };
            let both = k
                .overlay(
                    &a[i].geometry,
                    &b[j].geometry,
                    atlas_map::spatial::Overlay::Intersection,
                )
                .unwrap()
                .map_or(0., |g| k.area(&g).unwrap() / 1e6);
            shared += both / a[i].km2.max(b[j].km2);
            n += 1.;
        }
    }
    assert!(
        shared / n <= 0.7,
        "two seeds share {:.2} of their places",
        shared / n
    );
    assert_eq!(a.len(), again.len());
    for (x, y) in a.iter().zip(&again) {
        assert_eq!(x.km2, y.km2);
    }
    let shifted = rectangle(Bounds(-5. * KM, 0., 1000. * KM, 1000. * KM));
    let moved = run(1, &shifted);
    for p in a.iter().filter(|p| p.seed[0] > 200. * KM) {
        let c = k.interior_position(&p.geometry).unwrap();
        let Some(j) = the_place_at(&k, &moved, atlas_generation_v2::spatial::xy(c)) else {
            panic!("no place where one stood");
        };
        assert!(
            (moved[j].km2 - p.km2).abs() <= 0.1 * p.km2,
            "a place of {:.0} became {:.0} when the bounds moved",
            p.km2,
            moved[j].km2
        );
    }
}

/// Fixed parts are edges exactly: no place crosses from one into the other, and the
/// parts are covered.
#[test]
fn no_place_crosses_a_fixed_part() {
    let k = NativeGeos::new(0.02).unwrap();
    let ground = square(1000.);
    let parts = [
        rectangle(Bounds(0., 0., 430. * KM, 1000. * KM)),
        rectangle(Bounds(430. * KM, 0., 1000. * KM, 1000. * KM)),
    ];
    let places = form(
        &k,
        &Ground {
            area: &ground,
            parts: &parts,
        },
        &partition(4, 40_000.),
    )
    .unwrap();
    for p in &places {
        let shares: Vec<f64> = parts
            .iter()
            .map(|part| {
                k.overlay(&p.geometry, part, atlas_map::spatial::Overlay::Intersection)
                    .unwrap()
                    .map_or(0., |g| k.area(&g).unwrap() / 1e6)
            })
            .collect();
        assert!(
            shares.iter().filter(|&&s| s > 0.01).count() == 1,
            "a place in both parts: {shares:?}"
        );
    }
    let s = statistics(&k, &places, &ground, None, 4. * MESH).unwrap();
    assert!(s.covered >= 0.99, "parts covered {:.3}", s.covered);
}

/// `s` with pace swinging ±60% over swells the size of the places and edges warped 20 km
/// over 80 km swells.
fn noisy(s: Style<'_, [f64; 2]>) -> Style<'_, [f64; 2]> {
    Style {
        pace: Swell {
            strength: 0.6,
            scale_m: 200. * KM,
        },
        warp: Swell {
            strength: 20. * KM,
            scale_m: 80. * KM,
        },
        ..s
    }
}
/// For looking at: the places of a partition with a tolled boundary, and budgeted
/// places drawn out by the wind, written as GeoJSON to `.artifacts/forming/` at the
/// workspace root. Run with `--ignored`.
#[test]
#[ignore]
fn write_places_to_look_at() {
    let k = NativeGeos::new(0.02).unwrap();
    let ground = square(1000.);
    let dear = |a: &[f64; 2], b: &[f64; 2]| {
        if (a[0] < 500. * KM) != (b[0] < 500. * KM) {
            300. * KM
        } else {
            0.
        }
    };
    let regions = noisy(Style {
        scattered: Some(Scattered { km2: 40_000. }),
        extent: Extent::Partition { least_km2: 5_000. },
        ..style(1, &at, &even, &dear)
    });
    let windward = |_: &[f64; 2], step: [f64; 2]| 1. + step[1].abs() / step[0].hypot(step[1]);
    let sheets = noisy(Style {
        seeds: (0..5)
            .map(|i| Seed {
                at: [(150. + 170. * i as f64) * KM, (200. + 130. * i as f64) * KM],
                cause: None,
                km2: 8_000. * (1 + i) as f64,
                reach_m: f64::INFINITY,
            })
            .collect(),
        drag: Some(&windward),
        ..style(2, &at, &even, &open)
    });
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.artifacts/forming");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, style) in [("partition", regions), ("budget", sheets)] {
        let places = form(
            &k,
            &Ground {
                area: &ground,
                parts: &[],
            },
            &style,
        )
        .unwrap();
        let shapes: Vec<&Geometry> = places.iter().map(|p| &p.geometry).collect();
        std::fs::write(
            dir.join(format!("{name}.json")),
            serde_json::to_string(&shapes).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn adaptive_detail_map_sharpens_tolled_border_and_preserves_partition() {
    use atlas_generation_v2::detail::{DetailMap, DetailTrigger};
    use atlas_generation_v2::scale::WorldFrame;
    let k = NativeGeos::new(0.02).unwrap();
    let frame = Bounds(0., 0., 240. * KM, 240. * KM);
    let world = WorldFrame {
        bounds: frame,
        geography: None,
    };
    let ground = rectangle(frame);
    let base_m = 20. * KM;
    // Sub-cell winding suture contact x_suture(y) = 120 km + 5.5 km * sin(y / 11 km).
    let suture_x = |y: f64| 120. * KM + 5.5 * KM * (y / (11. * KM)).sin();
    let line_pts: Vec<[f64; 2]> = (0..=48)
        .map(|i| {
            let y = 240. * KM * i as f64 / 48.;
            [suture_x(y), y]
        })
        .collect();
    let triggers = vec![DetailTrigger::Path {
        points: line_pts,
        extra_half_width_m: 14. * KM,
        max_octaves: 3,
    }];
    let dm1 = DetailMap::build(world, frame, base_m, 1, triggers.clone());
    let dm8 = DetailMap::build(world, frame, base_m, 8, triggers);

    let run = |dm: &DetailMap| -> Vec<Place> {
        let sample = |p: [f64; 2]| Ok(p[0] >= suture_x(p[1]));
        let toll = |a: &bool, b: &bool| if a != b { 220. * KM } else { 0. };
        let s = Style {
            purpose: "adaptive suture partition",
            seed: 17,
            mesh_m: base_m,
            detail: Some(dm),
            sample: &sample,
            favour: &|_| 1.,
            toll: &toll,
            drag: None,
            seeds: vec![
                Seed {
                    at: [55. * KM, 120. * KM],
                    cause: None,
                    km2: 0.,
                    reach_m: f64::INFINITY,
                },
                Seed {
                    at: [185. * KM, 120. * KM],
                    cause: None,
                    km2: 0.,
                    reach_m: f64::INFINITY,
                },
            ],
            scattered: None,
            extent: Extent::Partition { least_km2: 1_000. },
            pace: Swell {
                strength: 0.,
                scale_m: 0.,
            },
            warp: Swell {
                strength: 0.,
                scale_m: 0.,
            },
        };
        form(
            &k,
            &Ground {
                area: &ground,
                parts: &[],
            },
            &s,
        )
        .unwrap()
    };

    let p1 = run(&dm1);
    let p8 = run(&dm8);
    let stats8 = statistics(&k, &p8, &ground, None, base_m).unwrap();
    assert_eq!(p8.len(), 2);
    assert!(
        (stats8.covered - 1.).abs() < 1e-4 && stats8.overlap_km2 < 1. && stats8.gap_km2 < 1.,
        "adaptive partition must stay watertight and overlap-free: {stats8:?}"
    );

    // Measure mean lateral deviation of the shared border from suture_x(y).
    let border_err = |places: &[Place]| -> (f64, usize) {
        let rim = k.boundary(&places[0].geometry).unwrap().unwrap();
        let pts: Vec<[f64; 2]> = match rim {
            Geometry::LineString { coordinates } => coordinates
                .into_iter()
                .map(atlas_generation_v2::spatial::xy)
                .collect(),
            Geometry::MultiLineString { coordinates } => coordinates
                .into_iter()
                .flatten()
                .map(atlas_generation_v2::spatial::xy)
                .collect(),
            _ => vec![],
        };
        let inner: Vec<[f64; 2]> = pts
            .into_iter()
            .filter(|p| p[0] > 80. * KM && p[0] < 160. * KM && p[1] > 25. * KM && p[1] < 215. * KM)
            .collect();
        let err = inner
            .iter()
            .map(|p| (p[0] - suture_x(p[1])).abs())
            .sum::<f64>()
            / inner.len().max(1) as f64;
        (err, inner.len())
    };
    let (err1, n1) = border_err(&p1);
    let (err8, n8) = border_err(&p8);
    assert!(
        n8 > n1 * 3 && err8 < err1 * 0.55,
        "8x border ({n8} pts, err {err8:.0} m) must track winding sub-cell suture closer than 1x ({n1} pts, {err1:.0} m)"
    );
}

#[test]
fn adaptive_triple_junction_and_bounded_sample_leave_no_slits_or_out_of_bounds_reads() {
    use atlas_generation_v2::detail::{DetailMap, DetailTrigger};
    use atlas_generation_v2::scale::WorldFrame;
    let k = NativeGeos::new(0.02).unwrap();
    let frame = Bounds(0., 0., 240. * KM, 240. * KM);
    let world = WorldFrame {
        bounds: frame,
        geography: None,
    };
    let ground = rectangle(frame);
    let base_m = 20. * KM;
    let triggers = vec![
        DetailTrigger::Path {
            points: vec![[120. * KM, 0.], [120. * KM, 130. * KM]],
            extra_half_width_m: 18. * KM,
            max_octaves: 3,
        },
        DetailTrigger::Path {
            points: vec![[0., 130. * KM], [240. * KM, 130. * KM]],
            extra_half_width_m: 18. * KM,
            max_octaves: 3,
        },
    ];
    let dm8 = DetailMap::build(world, frame, base_m, 8, triggers);

    let zone = |p: [f64; 2]| -> Result<u8, String> {
        if p[0] < frame.0 || p[0] > frame.2 || p[1] < frame.1 || p[1] > frame.3 {
            return Err(format!("out-of-frame sample at {p:?}"));
        }
        Ok(if p[1] > 130. * KM + 4. * KM * (p[0] / (14. * KM)).sin() {
            2
        } else if p[0] < 120. * KM + 4. * KM * (p[1] / (13. * KM)).cos() {
            0
        } else {
            1
        })
    };
    let toll = |a: &u8, b: &u8| if a != b { 180. * KM } else { 0. };
    let seeds = vec![
        Seed {
            at: [55. * KM, 60. * KM],
            cause: None,
            km2: 14_000.,
            reach_m: f64::INFINITY,
        },
        Seed {
            at: [185. * KM, 60. * KM],
            cause: None,
            km2: 14_000.,
            reach_m: f64::INFINITY,
        },
        Seed {
            at: [120. * KM, 190. * KM],
            cause: None,
            km2: 16_000.,
            reach_m: f64::INFINITY,
        },
    ];

    for extent in [Extent::Partition { least_km2: 1_000. }, Extent::Budget] {
        let s = Style {
            purpose: "triple junction slit check",
            seed: 31,
            mesh_m: base_m,
            detail: Some(&dm8),
            sample: &zone,
            favour: &|_| 1.,
            toll: &toll,
            drag: None,
            seeds: seeds.clone(),
            scattered: None,
            extent,
            pace: Swell {
                strength: 0.25,
                scale_m: 120. * KM,
            },
            warp: Swell {
                strength: 10. * KM,
                scale_m: 120. * KM,
            },
        };
        let places = form(
            &k,
            &Ground {
                area: &ground,
                parts: &[],
            },
            &s,
        )
        .unwrap();
        assert_eq!(places.len(), 3);
        for p in &places {
            match &p.geometry {
                Geometry::Polygon { coordinates } => assert_eq!(
                    coordinates.len(),
                    1,
                    "place must have zero interior T-vertex slit holes ({extent:?})"
                ),
                other => panic!("expected clean single Polygon, got {other:?}"),
            }
            let rim = k.boundary(&p.geometry).unwrap().unwrap();
            let perim_km = k.length(&rim).unwrap() / KM;
            assert!(
                perim_km < 900.,
                "perimeter {perim_km:.0} km indicates no hairline spikes ({extent:?})"
            );
        }
        if matches!(extent, Extent::Partition { .. }) {
            let stats = statistics(&k, &places, &ground, None, base_m).unwrap();
            assert!(
                (stats.covered - 1.).abs() < 1e-4 && stats.overlap_km2 < 1. && stats.gap_km2 < 1.,
                "triple-junction partition must stay watertight: {stats:?}"
            );
        }
    }
}
