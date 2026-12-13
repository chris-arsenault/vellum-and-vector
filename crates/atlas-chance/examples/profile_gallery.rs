//! Shape the same anchors by several characters at a world-like and a region-like
//! extent, and print each result as a shore for `scripts/coast-gallery.py shores`.
//!
//! cargo run --release -p atlas-chance --example profile_gallery -- OUT_DIR
//!
//! The characters here are sketches of Earth coast organisations for looking at the
//! shaper; the catalogue that products read lives with the coast process.
use atlas_chance::chance::Chance;
use atlas_chance::profile::{
    shape, Character, Course, Detached, Motif, Realization, Roughness, ScaleCurve, Setting,
    Stretch, Variation,
};
use std::f64::consts::TAU;

fn c(points: &[(f64, f64)]) -> ScaleCurve {
    ScaleCurve::new(points)
}
fn f(v: f64) -> ScaleCurve {
    ScaleCurve::flat(v)
}

fn varied() -> Variation {
    Variation {
        spread: 0.3,
        coupling: 0.6,
    }
}

pub fn fjord() -> Character {
    Character {
        roughness: Roughness {
            amplitude: c(&[(200., 0.08), (5_000., 0.05), (100_000., 0.08)]),
            cusp: f(0.3),
            skew: f(0.),
            patchiness: f(0.5),
            grain: f(1.5),
        },
        inlets: Motif {
            rate: c(&[
                (300., 0.06),
                (2_000., 0.08),
                (10_000., 0.08),
                (60_000., 0.06),
            ]),
            aspect: c(&[(300., 1.5), (2_000., 3.), (20_000., 5.)]),
            spread: f(0.4),
            taper: f(0.55),
            wander: f(0.15),
            lean: f(0.4),
            grain: f(0.5),
        },
        capes: Motif {
            rate: c(&[(300., 0.08), (5_000., 0.02)]),
            aspect: f(1.5),
            spread: f(0.4),
            taper: f(0.4),
            wander: f(0.2),
            lean: f(0.2),
            grain: f(0.3),
        },
        detached: Detached {
            rate: c(&[(200., 0.2), (2_000., 0.1), (20_000., 0.02)]),
            members: f(3.),
            offset: f(0.6),
            spread: f(1.2),
            elongation: f(1.8),
            parallel: f(0.3),
            grain: f(0.3),
        },
        variation: varied(),
    }
}

pub fn skerry() -> Character {
    Character {
        roughness: Roughness {
            amplitude: c(&[(200., 0.14), (5_000., 0.1), (100_000., 0.06)]),
            cusp: f(0.5),
            skew: f(0.),
            patchiness: f(0.6),
            grain: f(1.2),
        },
        inlets: Motif {
            rate: c(&[(200., 0.25), (1_000., 0.15), (5_000., 0.03)]),
            aspect: f(1.4),
            spread: f(0.5),
            taper: f(0.5),
            wander: f(0.5),
            lean: f(0.3),
            grain: f(0.2),
        },
        capes: Motif {
            rate: c(&[(200., 0.25), (1_000., 0.15), (5_000., 0.03)]),
            aspect: f(1.2),
            spread: f(0.5),
            taper: f(0.4),
            wander: f(0.5),
            lean: f(0.3),
            grain: f(0.2),
        },
        detached: Detached {
            rate: c(&[(200., 0.6), (1_000., 0.4), (5_000., 0.1), (50_000., 0.02)]),
            members: f(6.),
            offset: c(&[(200., 2.), (5_000., 1.)]),
            spread: f(2.5),
            elongation: f(1.7),
            parallel: f(0.2),
            grain: f(0.3),
        },
        variation: varied(),
    }
}

pub fn dalmatian() -> Character {
    Character {
        roughness: Roughness {
            amplitude: c(&[(200., 0.06), (100_000., 0.05)]),
            cusp: f(0.2),
            skew: f(0.),
            patchiness: f(0.3),
            grain: f(6.),
        },
        inlets: Motif {
            rate: c(&[(500., 0.05), (5_000., 0.06), (30_000., 0.03)]),
            aspect: f(3.),
            spread: f(0.4),
            taper: f(0.6),
            wander: f(0.05),
            lean: f(0.),
            grain: f(0.95),
        },
        capes: Motif {
            rate: c(&[(500., 0.05), (5_000., 0.06), (30_000., 0.03)]),
            aspect: f(3.5),
            spread: f(0.4),
            taper: f(0.4),
            wander: f(0.05),
            lean: f(0.),
            grain: f(0.95),
        },
        detached: Detached {
            rate: c(&[(500., 0.15), (5_000., 0.15), (50_000., 0.05)]),
            members: f(3.),
            offset: f(1.),
            spread: f(1.),
            elongation: f(4.5),
            parallel: f(0.),
            grain: f(0.95),
        },
        variation: varied(),
    }
}

pub fn barrier() -> Character {
    Character {
        roughness: Roughness {
            amplitude: c(&[(200., 0.02), (20_000., 0.03), (200_000., 0.05)]),
            cusp: f(0.),
            skew: f(0.),
            patchiness: f(0.3),
            grain: f(1.),
        },
        inlets: Motif {
            rate: c(&[(500., 0.03), (5_000., 0.02)]),
            aspect: f(0.8),
            spread: f(0.5),
            taper: f(0.6),
            wander: f(0.3),
            lean: f(0.2),
            grain: f(0.),
        },
        capes: Motif::none(),
        detached: Detached {
            rate: c(&[(1_000., 0.05), (8_000., 0.4), (40_000., 0.1)]),
            members: f(4.),
            offset: c(&[(1_000., 1.), (10_000., 0.2)]),
            spread: f(1.3),
            elongation: c(&[(1_000., 3.), (10_000., 10.)]),
            parallel: f(1.),
            grain: f(0.),
        },
        variation: varied(),
    }
}

pub fn headland() -> Character {
    Character {
        roughness: Roughness {
            amplitude: c(&[(200., 0.12), (5_000., 0.14), (100_000., 0.1)]),
            cusp: f(0.85),
            skew: f(0.2),
            patchiness: f(0.4),
            grain: f(1.),
        },
        inlets: Motif {
            rate: c(&[(1_000., 0.12), (8_000., 0.15)]),
            aspect: f(0.6),
            spread: f(0.3),
            taper: f(0.9),
            wander: f(0.1),
            lean: f(0.),
            grain: f(0.),
        },
        capes: Motif {
            rate: c(&[(300., 0.1), (3_000., 0.12)]),
            aspect: f(0.9),
            spread: f(0.4),
            taper: f(0.3),
            wander: f(0.2),
            lean: f(0.),
            grain: f(0.),
        },
        detached: Detached {
            rate: c(&[(200., 0.08), (2_000., 0.02)]),
            members: f(2.),
            offset: f(0.5),
            spread: f(0.6),
            elongation: f(1.5),
            parallel: f(0.2),
            grain: f(0.),
        },
        variation: varied(),
    }
}

/// A gently curving open course with land to its left: a region-like stretch.
fn region_anchor() -> Vec<[f64; 2]> {
    (0..=60)
        .map(|i| {
            let x = i as f64 * 1_000.;
            [x, 3_000. * (x / 60_000. * TAU * 0.7).sin()]
        })
        .collect()
}

/// A lumpy closed outline with land inside: a world-like continent.
fn world_anchor() -> Vec<[f64; 2]> {
    (0..240)
        .map(|i| {
            let a = TAU * i as f64 / 240.;
            let r = 700_000. * (1. + 0.15 * (2. * a).cos() + 0.1 * (3. * a + 1.).sin());
            [r * a.cos(), r * 0.7 * a.sin()]
        })
        .collect()
}

fn main() {
    let out = std::env::args().nth(1).expect("output directory");
    std::fs::create_dir_all(&out).unwrap();
    let characters: [(&str, Character); 5] = [
        ("fjord", fjord()),
        ("skerry", skerry()),
        ("dalmatian", dalmatian()),
        ("barrier", barrier()),
        ("headland", headland()),
    ];
    let only = std::env::args().nth(2);
    for seed in [1, 2] {
        for (name, character) in &characters {
            if only.as_deref().is_some_and(|o| o != *name) {
                continue;
            }
            for (extent, anchor, closed, finest, coarsest) in [
                ("region", region_anchor(), false, 100., 16_000.),
                ("world", world_anchor(), true, 4_000., 512_000.),
            ] {
                let started = std::time::Instant::now();
                let realization = Realization::new(Chance::named(seed, name).about(b"gallery"));
                let course = Course {
                    points: anchor.clone(),
                    closed,
                    stretches: vec![Stretch {
                        from: f64::MIN,
                        to: f64::MAX,
                        character,
                        realization,
                        grain: Some(0.6),
                    }],
                };
                let setting = Setting {
                    finest,
                    coarsest,
                    blend: coarsest,
                    field: Chance::named(seed, "gallery.field"),
                };
                let shaped = shape(&[course], &[], &setting);
                let (courses, mut rings) = if closed {
                    (Vec::new(), shaped.courses)
                } else {
                    (shaped.courses, Vec::new())
                };
                rings.extend(shaped.bodies.into_iter().map(|b| b.ring));
                let shore = serde_json::json!({
                    "profile": format!("{name}-s{seed}"),
                    "about": format!("{extent}, {:.1}s", started.elapsed().as_secs_f64()),
                    "courses": courses,
                    "rings": rings.into_iter().map(|mut r| { r.push(r[0]); r }).collect::<Vec<_>>(),
                });
                let path = format!("{out}/{name}-s{seed}-{extent}.json");
                std::fs::write(&path, shore.to_string()).unwrap();
                eprintln!("{path} {:.1}s", started.elapsed().as_secs_f64());
            }
        }
    }
}
